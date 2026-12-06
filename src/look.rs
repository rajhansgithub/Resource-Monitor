//! The nine looks: Lime Terminal, Tactile Hardware and Warm Bento (the first
//! three, never changed), the five that came with 2.32: Lime Terminal
//! Upgraded, Tactile Hardware Upgraded, Warm Bento Upgraded, Signal HUD and
//! Flash Protocol (`crate::looks`, one file each), and Default (2.37): the
//! clean Windows 11 look the app had before the looks, brought back and made
//! the default (`looks::classic`).
//!
//! A look is more than a colour theme: it sets the colours (each look has a
//! light and a dark pair), the typefaces, the corner radii, how bars and big
//! numbers are drawn and which page transition the main window plays. Every
//! surface (taskbar widget, details popup, main window, Achievements) asks
//! this module instead of hard-coding colours, so switching looks is live:
//! set the look, then repaint.
//!
//! Only the real 3D coin (`achievements::gpu`) is the same in every look.
//! Pure data plus a few font lookups; no per-frame cost.

use crate::render::Rgba;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// 01: charcoal, lime accent, monospace, dot-matrix bars, LED numerals.
    Lime,
    /// 06: cream / charcoal hardware panels, burnt orange, LCD readouts, VU meters.
    Tactile,
    /// 03: greige base, white and black rounded tiles, yellow accent.
    Bento,
    /// 2.32: Lime Terminal Upgraded (`looks::lime_up`).
    LimeUp,
    /// 2.32: Tactile Hardware Upgraded (`looks::tactile_up`).
    TactileUp,
    /// 2.32: Warm Bento Upgraded (`looks::bento_up`).
    BentoUp,
    /// 2.32: Signal HUD (`looks::hud`).
    Hud,
    /// 2.32: Flash Protocol (`looks::flash`).
    Flash,
    /// 2.37: "Default", the pre-2.22 Windows 11 look (`looks::classic`). It takes the original
    /// looks' code paths (family Bento: plain numbers, pills, smooth rings) with its own tokens,
    /// faces, page transition and sounds.
    Classic,
}

impl Look {
    /// Every look, in menu / card order. Indexes 0..=2 are the original three and never change.
    pub const ALL: [Look; 9] = [Look::Lime, Look::Tactile, Look::Bento, Look::LimeUp, Look::TactileUp, Look::BentoUp, Look::Hud, Look::Flash, Look::Classic];

    /// Order of the look cards and the tray Look menu: Default first, then the others as before.
    /// (`ALL` keeps the index order: `idx` / `from_idx` and saved ids depend on it.)
    pub const MENU: [Look; 9] = [Look::Classic, Look::Lime, Look::Tactile, Look::Bento, Look::LimeUp, Look::TactileUp, Look::BentoUp, Look::Hud, Look::Flash];

    /// The look of a new install and of everyone once after 2.37 (`Settings::look_rev`).
    pub const DEFAULT: Look = Look::Classic;

    pub fn key(self) -> &'static str {
        match self {
            Look::Lime => "lime",
            Look::Tactile => "tactile",
            Look::Bento => "bento",
            Look::LimeUp => "lime_up",
            Look::TactileUp => "tactile_up",
            Look::BentoUp => "bento_up",
            Look::Hud => "hud",
            Look::Flash => "flash",
            Look::Classic => "default",
        }
    }

    /// The original look this one draws like wherever a look-specific drawing has not been written
    /// yet (`looks::*` fill the hooks in). Code that used to branch on the three looks branches on
    /// this, so the old three take exactly their old path.
    pub fn family(self) -> Look {
        match self {
            Look::Lime | Look::LimeUp | Look::Hud | Look::Flash => Look::Lime,
            Look::Tactile | Look::TactileUp => Look::Tactile,
            Look::Bento | Look::BentoUp | Look::Classic => Look::Bento,
        }
    }

    /// One of the five looks added in 2.32 (the old three and Default route to their original code).
    pub fn is_new(self) -> bool {
        self.idx() >= 3 && self != Look::Classic
    }

    pub fn parse(s: &str) -> Option<Look> {
        match s.trim().to_ascii_lowercase().as_str() {
            "lime" | "lime_terminal" | "terminal" => Some(Look::Lime),
            "tactile" | "tactile_hardware" | "hardware" => Some(Look::Tactile),
            "bento" | "warm_bento" => Some(Look::Bento),
            "lime_up" | "lime_terminal_upgraded" | "lime_upgraded" => Some(Look::LimeUp),
            "tactile_up" | "tactile_hardware_upgraded" | "tactile_upgraded" => Some(Look::TactileUp),
            "bento_up" | "warm_bento_upgraded" | "bento_upgraded" => Some(Look::BentoUp),
            "hud" | "signal_hud" => Some(Look::Hud),
            "flash" | "flash_protocol" => Some(Look::Flash),
            "default" | "classic" | "fluent" => Some(Look::Classic),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Look::Lime => "Lime Terminal",
            Look::Tactile => "Tactile Hardware",
            Look::Bento => "Warm Bento",
            Look::LimeUp => "Lime Terminal Upgraded",
            Look::TactileUp => "Tactile Hardware Upgraded",
            Look::BentoUp => "Warm Bento Upgraded",
            Look::Hud => "Signal HUD",
            Look::Flash => "Flash Protocol",
            Look::Classic => "Default",
        }
    }

    /// One line under the name on the look cards.
    pub fn blurb(self) -> &'static str {
        match self {
            Look::Lime => "Mono type, dot-matrix bars, LED numbers",
            Look::Tactile => "LCD readouts, VU needles, keycaps",
            Look::Bento => "Rounded tiles, big numbers, warm yellow",
            Look::LimeUp => "Terminal panes, log rhythm, lime phosphor",
            Look::TactileUp => "Faceplates, screws, printer slot, LCD",
            Look::BentoUp => "Squishy tiles, compartments, springy pop",
            Look::Hud => "Reticle brackets, crosshairs, signal orange",
            Look::Flash => "Stepped pixels, giant echo words, one flooding hue per page",
            Look::Classic => "Clean Windows 11: soft cards, ring gauges, Segoe UI",
        }
    }

    pub fn idx(self) -> usize {
        self as usize
    }

    pub fn from_idx(i: usize) -> Look {
        Look::ALL[i.min(Look::ALL.len() - 1)]
    }

    /// The Bluetooth page layout this look opens with (0 List, 1 Rack, 2 Hero).
    pub fn bt_layout(self) -> u8 {
        match self {
            Look::Lime => 0,
            Look::Tactile => 1,
            Look::Bento => 2,
            Look::LimeUp | Look::Hud | Look::Flash => 0,
            Look::TactileUp => 1,
            Look::BentoUp => 2,
            Look::Classic => 0,
        }
    }

    /// The page transition of the main window and its length.
    pub fn transition(self) -> (Transition, f32) {
        match self {
            Look::Lime => (Transition::Boot, 0.550),
            Look::Tactile => (Transition::Flap, 0.813),
            Look::Bento => (Transition::Splash, 0.406),
            l => crate::looks::transition(l),
        }
    }
}

/// Main-window page change animations (see `transition`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    /// Lime: panel frames draw as outlines, panels power on in reading order,
    /// numbers lamp-test, a segmented loading bar runs along the top.
    Boot,
    /// Tactile: split-flap rows flip to the new page, top to bottom.
    Flap,
    /// Bento: a yellow panel with a bowed edge sweeps across and lifts off.
    Splash,
    /// The 2.32 looks' own transitions (`looks::<look>::transition`). Until a look draws its own
    /// (`looks::transition_frame` returns true) they play their family's `base()`.
    LimeUp,
    TactileUp,
    BentoUp,
    Hud,
    Flash,
    /// Default: the new page fades in and settles up into place (Windows 11 page entrance).
    Classic,
}

impl Transition {
    /// The 2.32 look this transition belongs to (`None` for the original three).
    pub fn look(self) -> Option<Look> {
        match self {
            Transition::LimeUp => Some(Look::LimeUp),
            Transition::TactileUp => Some(Look::TactileUp),
            Transition::BentoUp => Some(Look::BentoUp),
            Transition::Hud => Some(Look::Hud),
            Transition::Flash => Some(Look::Flash),
            Transition::Classic => Some(Look::Classic),
            Transition::Boot | Transition::Flap | Transition::Splash => None,
        }
    }

    /// The original transition this one falls back to.
    pub fn base(self) -> Transition {
        match self {
            Transition::Boot | Transition::LimeUp | Transition::Hud | Transition::Flash => Transition::Boot,
            Transition::Flap | Transition::TactileUp => Transition::Flap,
            Transition::Splash | Transition::BentoUp | Transition::Classic => Transition::Splash,
        }
    }
}

static LOOK: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Look {
    Look::from_idx(LOOK.load(Relaxed) as usize)
}

pub fn set(l: Look) {
    LOOK.store(l as u8, Relaxed);
}

static DARK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// The app's light/dark mode, for code that has no palette handed to it.
pub fn set_dark(d: bool) {
    DARK.store(d, Relaxed);
}

/// Tokens of the current look in the app's current mode.
pub fn live() -> Tokens {
    tokens(DARK.load(Relaxed))
}

pub(crate) const fn hx(v: u32) -> Rgba {
    Rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
}

pub(crate) const fn hxa(v: u32, a: u8) -> Rgba {
    Rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, a)
}

/// How the big numbers are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numerals {
    /// Lit LED digits with dim "8" ghosts behind them.
    Led,
    /// LCD segment glass: ink on a tinted well.
    Lcd,
    /// Large light sans with smaller units.
    Display,
    /// The 2.32 looks' numerals (`looks::numeral`); `base()` until drawn.
    TermUp,
    LcdUp,
    DisplayUp,
    Hud,
    Flash,
}

impl Numerals {
    pub fn base(self) -> Numerals {
        match self {
            Numerals::Led | Numerals::TermUp | Numerals::Hud | Numerals::Flash => Numerals::Led,
            Numerals::Lcd | Numerals::LcdUp => Numerals::Lcd,
            Numerals::Display | Numerals::DisplayUp => Numerals::Display,
        }
    }
}

/// How bars and meters are drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bars {
    /// Rows of square dots, lit up to the value.
    Dots,
    /// Segment LED ladder (VU style) in a recessed well.
    Ladder,
    /// Thick rounded pill on a soft track.
    Pill,
    /// The 2.32 looks' bars (`looks::meter`); `base()` until drawn.
    TermUp,
    LadderUp,
    PillUp,
    Hud,
    Flash,
}

impl Bars {
    pub fn base(self) -> Bars {
        match self {
            Bars::Dots | Bars::TermUp | Bars::Hud | Bars::Flash => Bars::Dots,
            Bars::Ladder | Bars::LadderUp => Bars::Ladder,
            Bars::Pill | Bars::PillUp => Bars::Pill,
        }
    }
}

/// Every colour and shape decision of a look, for one light/dark pair.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)]
pub struct Tokens {
    pub look: Look,
    pub dark: bool,
    /// Window / widget base.
    pub bg: Rgba,
    /// Panels and cards.
    pub panel: Rgba,
    /// Raised fills: hovered rows, chips, controls.
    pub raised: Rgba,
    /// Pressed fills and the strongest neutral fill.
    pub raised2: Rgba,
    /// Recessed wells (LCD glass, meter tracks).
    pub well: Rgba,
    pub border: Rgba,
    pub border2: Rgba,
    /// Body text: at least 4.5:1 on every neutral surface (bg, panel,
    /// raised, raised2, well).
    pub fg: Rgba,
    /// Secondary text: at least 4.5:1 on every neutral surface.
    pub dim: Rgba,
    /// Unlit dots, ghosts and disabled glyph strokes. Not a text colour:
    /// disabled or muted text uses `dim` (see the source guard in the tests).
    pub off: Rgba,
    /// The one accent of the look, also used as text: at least 4.5:1 on
    /// bg, panel and raised. `good` / `warn` / `crit` follow the same rule.
    pub accent: Rgba,
    /// Accent used as a large fill (Lime light uses the bright lime here).
    pub accent_fill: Rgba,
    /// Text on `accent_fill` (at least 4.5:1). For any other fill use `on`.
    pub on_accent: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub crit: Rgba,
    /// Unlit dots / segments / empty track.
    pub track: Rgba,
    /// LCD readout ink and the unlit-segment ghost (Tactile; others reuse fg).
    pub lcd: Rgba,
    pub lcd_ink: Rgba,
    pub lcd_ghost: Rgba,
    /// Bento's inverted tile (black in light, cream in dark) and its text.
    pub alt: Rgba,
    pub alt_fg: Rgba,
    pub alt_dim: Rgba,
    /// Corner radii in epx: panels/cards, standard controls, the widget pill.
    pub r_card: i32,
    pub r_ctl: i32,
    pub r_widget: i32,
    pub numerals: Numerals,
    pub bars: Bars,
    /// Labels in capitals with wide tracking (mono labels).
    pub caps: bool,
}

pub fn tokens(dark: bool) -> Tokens {
    tokens_for(current(), dark)
}

pub fn tokens_for(look: Look, dark: bool) -> Tokens {
    match (look, dark) {
        (Look::Lime, true) => Tokens {
            look,
            dark,
            bg: hx(0x101112),
            panel: hx(0x17191B),
            raised: hx(0x1D1F21),
            raised2: hx(0x26292C),
            well: hx(0x0C0D0E),
            border: hx(0x2A2D30),
            border2: hx(0x3B4044),
            fg: hx(0xE8EAE3),
            dim: hx(0x92978E),
            off: hx(0x575C54),
            accent: hx(0xC6F24E),
            accent_fill: hx(0xC6F24E),
            on_accent: hx(0x101112),
            good: hx(0xC6F24E),
            warn: hx(0xFFB340),
            crit: hx(0xFF5A4A),
            track: hxa(0xE8EAE3, 0x1A),
            lcd: hx(0x0C0D0E),
            lcd_ink: hx(0xC6F24E),
            lcd_ghost: hxa(0xC6F24E, 0x14),
            alt: hx(0xC6F24E),
            alt_fg: hx(0x101112),
            alt_dim: hx(0x3B4A12),
            r_card: 4,
            r_ctl: 2,
            r_widget: 3,
            numerals: Numerals::Led,
            bars: Bars::Dots,
            caps: true,
        },
        (Look::Lime, false) => Tokens {
            look,
            dark,
            bg: hx(0xECEEE6),
            panel: hx(0xF7F8F3),
            raised: hx(0xEEF0E7),
            raised2: hx(0xE2E5D8),
            well: hx(0xE2E5D8),
            border: hx(0xD2D6C6),
            border2: hx(0xB9BEAA),
            fg: hx(0x16180F),
            dim: hx(0x606555),
            off: hx(0x979D8A),
            accent: hx(0x547300),
            accent_fill: hx(0xC6F24E),
            on_accent: hx(0x101112),
            good: hx(0x547300),
            warn: hx(0x9C5A00),
            crit: hx(0xC42F1C),
            track: hxa(0x16180F, 0x21),
            lcd: hx(0x101112),
            lcd_ink: hx(0xC6F24E),
            lcd_ghost: hxa(0xC6F24E, 0x14),
            alt: hx(0x101112),
            alt_fg: hx(0xC6F24E),
            alt_dim: hx(0x7D8279),
            r_card: 4,
            r_ctl: 2,
            r_widget: 3,
            numerals: Numerals::Led,
            bars: Bars::Dots,
            caps: true,
        },
        (Look::Tactile, true) => Tokens {
            look,
            dark,
            bg: hx(0x1D1D1F),
            panel: hx(0x262628),
            raised: hx(0x2E2E31),
            raised2: hx(0x36363A),
            well: hx(0x141415),
            border: hx(0x36363A),
            border2: hx(0x0C0C0D),
            fg: hx(0xEBE7DF),
            dim: hx(0xA8A49B),
            off: hx(0x5C5953),
            accent: hx(0xEB7A4C),
            accent_fill: hx(0xE8622C),
            on_accent: hx(0x1D1D1F),
            good: hx(0x7FAE62),
            warn: hx(0xE0A43C),
            crit: hx(0xEC766B),
            track: hx(0x343438),
            lcd: hx(0x0D0C0A),
            lcd_ink: hx(0xF0A064),
            lcd_ghost: hxa(0xF0A064, 0x13),
            alt: hx(0x141415),
            alt_fg: hx(0xEBE7DF),
            alt_dim: hx(0x8D887F),
            r_card: 10,
            r_ctl: 6,
            r_widget: 6,
            numerals: Numerals::Lcd,
            bars: Bars::Ladder,
            caps: true,
        },
        (Look::Tactile, false) => Tokens {
            look,
            dark,
            bg: hx(0xECE6DA),
            panel: hx(0xF5F0E6),
            raised: hx(0xE9E2D4),
            raised2: hx(0xDDD5C6),
            well: hx(0xDDD5C6),
            border: hx(0xD3CAB8),
            border2: hx(0xC9BFAB),
            fg: hx(0x1F1D1A),
            dim: hx(0x615C52),
            off: hx(0xA69E90),
            accent: hx(0xAA4519),
            accent_fill: hx(0xE8622C),
            on_accent: hx(0x1D1D1F),
            good: hx(0x4B6D3A),
            warn: hx(0x845C15),
            crit: hx(0xB83329),
            track: hx(0xCFC5B0),
            lcd: hx(0xC9CDB8),
            lcd_ink: hx(0x2A2D22),
            lcd_ghost: hxa(0x2A2D22, 0x17),
            alt: hx(0x1F1D1A),
            alt_fg: hx(0xF5F0E6),
            alt_dim: hx(0x8D887F),
            r_card: 10,
            r_ctl: 6,
            r_widget: 6,
            numerals: Numerals::Lcd,
            bars: Bars::Ladder,
            caps: true,
        },
        (Look::Bento, true) => Tokens {
            look,
            dark,
            bg: hx(0x161513),
            panel: hx(0x22201D),
            raised: hx(0x2B2825),
            raised2: hx(0x34302C),
            well: hx(0x34302C),
            border: hxa(0xFFFFFF, 0x14),
            border2: hxa(0xFFFFFF, 0x24),
            fg: hx(0xF1ECE4),
            dim: hx(0xA49E95),
            off: hx(0x625D56),
            accent: hx(0xF5C842),
            accent_fill: hx(0xF5C842),
            on_accent: hx(0x1A1816),
            good: hx(0x5DB27A),
            warn: hx(0xEE8F3A),
            crit: hx(0xE76E5E),
            track: hx(0x34302C),
            lcd: hx(0x22201D),
            lcd_ink: hx(0xF1ECE4),
            lcd_ghost: hxa(0xF1ECE4, 0x10),
            alt: hx(0xEFE9DF),
            alt_fg: hx(0x1A1816),
            alt_dim: hx(0x6F695F),
            r_card: 22,
            r_ctl: 999,
            r_widget: 12,
            numerals: Numerals::Display,
            bars: Bars::Pill,
            caps: false,
        },
        (Look::Bento, false) => Tokens {
            look,
            dark,
            bg: hx(0xE6E1DA),
            panel: hx(0xFFFFFF),
            raised: hx(0xF3F0EA),
            raised2: hx(0xECE7DF),
            well: hx(0xECE7DF),
            border: hxa(0x1A1816, 0x17),
            border2: hxa(0x1A1816, 0x2A),
            fg: hx(0x1A1816),
            dim: hx(0x67635E),
            off: hx(0xB3ADA4),
            accent: hx(0x7E5E00),
            accent_fill: hx(0xF5C842),
            on_accent: hx(0x1A1816),
            good: hx(0x386F4A),
            warn: hx(0x94521D),
            crit: hx(0xAC3E30),
            track: hx(0xECE7DF),
            lcd: hx(0xFFFFFF),
            lcd_ink: hx(0x1A1816),
            lcd_ghost: hxa(0x1A1816, 0x0C),
            alt: hx(0x111111),
            alt_fg: hx(0xFFFFFF),
            alt_dim: hx(0xA39D94),
            r_card: 22,
            r_ctl: 999,
            r_widget: 12,
            numerals: Numerals::Display,
            bars: Bars::Pill,
            caps: false,
        },
        // The 2.32 looks keep their tokens in their own files.
        _ => crate::looks::tokens(look, dark),
    }
}

// ------------------------------------------------------------------ contrast

/// WCAG 2 AA minimum contrast for normal-size text.
pub const MIN_TEXT: f32 = 4.5;

/// sRGB channel to linear light, from a table built once.
fn lin(v: u8) -> f32 {
    use std::sync::OnceLock;
    static LUT: OnceLock<[f32; 256]> = OnceLock::new();
    LUT.get_or_init(|| {
        let mut t = [0.0f32; 256];
        for (i, x) in t.iter_mut().enumerate() {
            let c = i as f32 / 255.0;
            *x = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        }
        t
    })[v as usize]
}

/// WCAG relative luminance (alpha ignored).
pub fn luminance(c: Rgba) -> f32 {
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// WCAG contrast ratio of two opaque colours, 1..=21.
pub fn contrast(a: Rgba, b: Rgba) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// `top` painted over `under` (source-over); the result is opaque. Use it to
/// measure a translucent fill or tint against the surface it really sits on.
pub fn over(top: Rgba, under: Rgba) -> Rgba {
    let a = top.3 as f32 / 255.0;
    let f = |t: u8, u: u8| (u as f32 + (t as f32 - u as f32) * a).round() as u8;
    Rgba(f(top.0, under.0), f(top.1, under.1), f(top.2, under.2), 255)
}

/// Of the two inks, the one that reads best on the opaque `fill`; pure black
/// or white when neither reaches `MIN_TEXT`.
pub fn best_ink(fill: Rgba, dark_ink: Rgba, light_ink: Rgba) -> Rgba {
    let (cd, cl) = (contrast(dark_ink, fill), contrast(light_ink, fill));
    let (ink, c) = if cd >= cl { (dark_ink, cd) } else { (light_ink, cl) };
    if c >= MIN_TEXT {
        return ink;
    }
    let (k, w) = (Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255));
    if contrast(k, fill) >= contrast(w, fill) {
        k
    } else {
        w
    }
}

/// Text ink for any fill when no look is at hand (near-black or white).
pub fn ink_on(fill: Rgba) -> Rgba {
    best_ink(over(fill, Rgba::rgb(0, 0, 0)), Rgba::rgb(0x14, 0x18, 0x1d), Rgba::rgb(255, 255, 255))
}

/// `c` as text on the opaque `under`: itself when it already reaches
/// `MIN_TEXT`, else mixed toward `toward` in tenths until it does. Keeps the
/// hue cue of status and metric colours while staying readable.
pub fn readable(c: Rgba, under: Rgba, toward: Rgba) -> Rgba {
    let c = over(c, under);
    if contrast(c, under) >= MIN_TEXT {
        return c;
    }
    for k in 1..=10 {
        let m = c.mix(toward, k as f32 / 10.0);
        if contrast(m, under) >= MIN_TEXT {
            return m;
        }
    }
    best_ink(under, toward, toward)
}

impl Tokens {
    /// The look's darkest neutral ink (dark mode: its background; light: its text).
    pub fn dark_ink(&self) -> Rgba {
        if self.dark {
            self.bg
        } else {
            self.fg
        }
    }

    /// The look's lightest neutral ink (dark mode: its text; light: its panels).
    pub fn light_ink(&self) -> Rgba {
        if self.dark {
            self.fg
        } else {
            self.panel
        }
    }

    /// Text colour for a fill that sits on a panel: the look's own dark or
    /// light ink, whichever reads better (translucent fills are composited
    /// over the panel first).
    pub fn on(&self, fill: Rgba) -> Rgba {
        self.on_over(fill, self.panel)
    }

    /// Like `on`, for a fill drawn over `under` instead of a panel.
    pub fn on_over(&self, fill: Rgba, under: Rgba) -> Rgba {
        let under = over(under, self.bg);
        best_ink(over(fill, under), self.dark_ink(), self.light_ink())
    }

    #[allow(dead_code)]
    pub fn on_good(&self) -> Rgba {
        self.on(self.good)
    }

    #[allow(dead_code)]
    pub fn on_warn(&self) -> Rgba {
        self.on(self.warn)
    }

    pub fn on_crit(&self) -> Rgba {
        self.on(self.crit)
    }

    /// A colour (metric, tier, status, user pick) as text on `under` (which
    /// may itself be a tint; it is composited over a panel): nudged toward the
    /// look's best ink until it reaches `MIN_TEXT`.
    pub fn legible(&self, c: Rgba, under: Rgba) -> Rgba {
        let under = over(under, over(self.panel, self.bg));
        readable(c, under, best_ink(under, self.dark_ink(), self.light_ink()))
    }

    /// Text that warms with load: `base` until 25 points under `warn`, then
    /// toward the look's `warn`, then `crit`. Every step stays readable on
    /// the look's surfaces (tested), unlike the bright graphic heat colours.
    pub fn heat_ink(&self, base: Rgba, pct: f32, warn: f32, crit: f32) -> Rgba {
        let lo = (warn - 25.0).max(1.0);
        if pct <= lo {
            base
        } else if pct <= warn {
            base.mix(self.warn, (pct - lo) / (warn - lo).max(1.0))
        } else if pct <= crit {
            self.warn.mix(self.crit, (pct - warn) / (crit - warn).max(1.0))
        } else {
            self.crit
        }
    }
}

// ------------------------------------------------------------------ type

/// Typefaces of a look. Only fonts that ship with Windows 10/11 are used,
/// each with a fallback that is always present.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // `lcd` is read by the Tactile Up numerals
pub struct Faces {
    /// Body text and controls.
    pub ui: &'static str,
    /// Page titles and headlines.
    pub display: &'static str,
    /// Labels, ids, units.
    pub mono: &'static str,
    /// Big numbers.
    pub num: &'static str,
    /// The face of numerals 28 px and larger (pixel / LED / LCD faces are only readable that big);
    /// the same as `num` in the original three looks.
    pub lcd: &'static str,
    /// Weight of titles (Bento is bold, the others regular-ish).
    pub title_weight: i32,
    /// Weight of the big numbers.
    pub num_weight: i32,
}

pub fn faces() -> Faces {
    faces_for(current())
}

pub fn faces_for(look: Look) -> Faces {
    use std::sync::OnceLock;
    static MONO: OnceLock<&'static str> = OnceLock::new();
    static DIN: OnceLock<&'static str> = OnceLock::new();
    static DISPLAY: OnceLock<&'static str> = OnceLock::new();
    // Bundled first (src/fonts.rs); the system faces are only a fallback.
    let bundled = crate::fonts::ready();
    let mono = *MONO.get_or_init(|| {
        if bundled {
            crate::fonts::MONO
        } else {
            has_face("Cascadia Mono").unwrap_or("Consolas")
        }
    });
    let din = *DIN.get_or_init(|| {
        if bundled {
            crate::fonts::DIN
        } else {
            has_face("Bahnschrift").unwrap_or_else(crate::render::ui_face)
        }
    });
    let sans = *DISPLAY.get_or_init(|| {
        if bundled {
            crate::fonts::SANS
        } else {
            has_face("Segoe UI Variable Display").unwrap_or_else(crate::render::ui_face)
        }
    });
    let ui = if bundled { sans } else { crate::render::ui_face() };
    match look {
        Look::Lime => Faces { ui: mono, display: mono, mono, num: mono, lcd: mono, title_weight: 600, num_weight: 300 },
        Look::Tactile => Faces { ui: din, display: din, mono, num: mono, lcd: mono, title_weight: 600, num_weight: 400 },
        Look::Bento => Faces { ui, display: sans, mono, num: sans, lcd: sans, title_weight: 700, num_weight: 600 },
        // The 2.32 looks start from their family's faces and set their own (bundled, see `fonts`).
        l => crate::looks::faces(l, faces_for(l.family()), bundled),
    }
}

/// `Some(name)` when the system has that font.
pub(crate) fn has_face(want: &'static str) -> Option<&'static str> {
    #[cfg(windows)]
    unsafe {
        use crate::render::create_font;
        use windows_sys::Win32::Graphics::Gdi::*;
        let dc = CreateCompatibleDC(std::ptr::null_mut());
        let f = create_font(12, 400, want, true);
        let old = SelectObject(dc, f);
        let mut buf = [0u16; 64];
        let n = GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr());
        SelectObject(dc, old);
        DeleteObject(f);
        DeleteDC(dc);
        let got = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
        got.eq_ignore_ascii_case(want).then_some(want)
    }
    #[cfg(not(windows))]
    {
        let _ = want;
        None
    }
}

/// Card radius (epx) of the current look; the same in light and dark.
pub fn current_card_radius() -> i32 {
    tokens_for(current(), true).r_card
}

/// A label as the look writes it: capitals for Lime and Tactile.
pub fn label(s: &str) -> String {
    if crate::looks::caps(current()) {
        s.to_uppercase()
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_lists_every_look_once_default_first() {
        assert_eq!(Look::MENU[0], Look::DEFAULT);
        for l in Look::ALL {
            assert_eq!(Look::MENU.iter().filter(|m| **m == l).count(), 1, "{l:?}");
        }
    }

    #[test]
    fn keys_round_trip() {
        for l in Look::ALL {
            assert_eq!(Look::parse(l.key()), Some(l));
            assert_eq!(Look::from_idx(l.idx()), l);
        }
        assert_eq!(Look::parse("nope"), None);
    }

    /// Every text / surface pair a look can draw, by name.
    fn pairs(t: &Tokens) -> Vec<(String, Rgba, Rgba)> {
        let base = t.bg;
        let o = |c: Rgba| over(c, base);
        let panel = o(t.panel);
        // Neutral surfaces text sits on: window, cards, hovered / pressed
        // fills, wells, and the translucent hover / selected tints of cards.
        let neutral = [
            ("bg", o(t.bg)),
            ("panel", panel),
            ("raised", o(t.raised)),
            ("raised2", o(t.raised2)),
            ("well", o(t.well)),
            ("panel+fg@14 (sub)", over(t.fg.with_a(14), panel)),
            ("panel+fg@26 (hover)", over(t.fg.with_a(26), panel)),
        ];
        let mut v = Vec::new();
        for (tn, tc) in [("fg", t.fg), ("dim", t.dim)] {
            for (sn, sc) in neutral {
                v.push((format!("{tn} on {sn}"), tc, sc));
            }
        }
        // Accent and status colours are text too (values, links, labels).
        let status = [("accent", t.accent), ("good", t.good), ("warn", t.warn), ("crit", t.crit)];
        for (tn, tc) in status {
            for (sn, sc) in &neutral[..3] {
                v.push((format!("{tn} on {sn}"), tc, *sc));
            }
            v.push((format!("{tn} on panel+fg@14 (sub)"), tc, neutral[5].1));
        }
        // fg on the selected segment of a range / tab control.
        v.push(("fg on panel+fg@46 (selected segment)".into(), t.fg, over(t.fg.with_a(46), panel)));
        // fg over history areas and tone tints.
        for (n, c) in [("accent", t.accent), ("accent_fill", t.accent_fill), ("good", t.good), ("warn", t.warn), ("crit", t.crit)] {
            v.push((format!("fg on {n}@70 area"), t.fg, over(c.with_a(70), panel)));
        }
        // The look's own inverted tile and LCD glass.
        v.push(("alt_fg on alt".into(), t.alt_fg, o(t.alt)));
        v.push(("alt_dim on alt".into(), t.alt_dim, o(t.alt)));
        v.push(("lcd_ink on lcd".into(), t.lcd_ink, o(t.lcd)));
        // Fixed ink on the accent fill.
        v.push(("on_accent on accent_fill".into(), t.on_accent, o(t.accent_fill)));
        // Derived ink on every fill a pill, badge, button or chip uses, in
        // its rest, hover and pressed shades, solid and as a tint.
        let shade = if t.dark { Rgba::rgb(0, 0, 0) } else { Rgba::rgb(255, 255, 255) };
        for (n, c) in [("accent_fill", t.accent_fill), ("accent", t.accent), ("good", t.good), ("warn", t.warn), ("crit", t.crit), ("fg", t.fg), ("alt", t.alt)] {
            for (sn, f) in [
                ("", c),
                (" hover", c.mix(t.fg, 0.15)),
                (" hover2", c.mix(t.fg, 0.12)),
                (" shade.1", c.mix(shade, 0.1)),
                (" shade.2", c.mix(shade, 0.2)),
                ("@40 tint", c.with_a(40)),
                ("@70 tint", c.with_a(70)),
            ] {
                let fill = over(f, panel);
                v.push((format!("on({n}{sn})"), t.on(f), fill));
            }
        }
        for (n, c) in [("good", t.good), ("warn", t.warn), ("crit", t.crit)] {
            let ink = match n {
                "good" => t.on_good(),
                "warn" => t.on_warn(),
                _ => t.on_crit(),
            };
            v.push((format!("on_{n} on {n}"), ink, over(c, panel)));
        }
        // The load-warmed text ramp, on cards and the window.
        for base_n in ["fg", "dim"] {
            let b = if base_n == "fg" { t.fg } else { t.dim };
            for pct in (0..=100).step_by(5) {
                let c = t.heat_ink(b, pct as f32, 70.0, 90.0);
                for (sn, sc) in &neutral[..3] {
                    v.push((format!("heat_ink({base_n}, {pct}%) on {sn}"), c, *sc));
                }
            }
        }
        v
    }

    #[test]
    fn text_contrast() {
        let mut bad = Vec::new();
        let mut n = 0;
        for l in Look::ALL {
            for dark in [true, false] {
                let t = tokens_for(l, dark);
                for (name, ink, under) in pairs(&t) {
                    n += 1;
                    let r = contrast(over(ink, under), under);
                    if r < MIN_TEXT {
                        bad.push(format!("{} {}: {} = {:.2}:1", l.name(), if dark { "dark" } else { "light" }, name, r));
                    }
                }
            }
        }
        println!("text_contrast: {n} pairs checked");
        assert!(bad.is_empty(), "{} text pairs below {MIN_TEXT}:1\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn graphics_contrast() {
        // Accents and status colours as marks (bars, rings, dots): 3:1 on cards.
        let mut bad = Vec::new();
        for l in Look::ALL {
            for dark in [true, false] {
                let t = tokens_for(l, dark);
                for (n, c) in [("accent", t.accent), ("good", t.good), ("warn", t.warn), ("crit", t.crit)] {
                    let r = contrast(c, over(t.panel, t.bg));
                    if r < 3.0 {
                        bad.push(format!("{} {}: {n} on panel = {r:.2}:1", l.name(), dark));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn helpers_always_reach_aa() {
        // Any fill, any colour: `on`, `ink_on` and `legible` never return
        // ink below 4.5:1, in every look and mode.
        let mut bad = Vec::new();
        let steps = [0u8, 34, 68, 102, 119, 136, 153, 170, 204, 238, 255];
        for l in Look::ALL {
            for dark in [true, false] {
                let t = tokens_for(l, dark);
                for &r in &steps {
                    for &g in &steps {
                        for &b in &steps {
                            let c = Rgba::rgb(r, g, b);
                            let fill = over(c, over(t.panel, t.bg));
                            let k = contrast(t.on(c), fill);
                            if k < MIN_TEXT {
                                bad.push(format!("{} {dark}: on({c:?}) = {k:.2}", l.name()));
                            }
                            let k = contrast(ink_on(c), c);
                            if k < MIN_TEXT {
                                bad.push(format!("ink_on({c:?}) = {k:.2}"));
                            }
                            for (sn, s) in [("panel", t.panel), ("raised", t.raised), ("fg", t.fg), ("accent_fill", t.accent_fill)] {
                                let under = over(s, t.bg);
                                let k = contrast(t.legible(c, s), under);
                                if k < MIN_TEXT {
                                    bad.push(format!("{} {dark}: legible({c:?}) on {sn} = {k:.2}", l.name()));
                                }
                            }
                        }
                    }
                }
            }
        }
        bad.dedup();
        assert!(bad.is_empty(), "{} cases\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    }

    #[test]
    fn contrast_maths() {
        assert!((contrast(Rgba::rgb(0, 0, 0), Rgba::rgb(255, 255, 255)) - 21.0).abs() < 0.01);
        assert!((contrast(Rgba::rgb(119, 119, 119), Rgba::rgb(255, 255, 255)) - 4.48).abs() < 0.01);
        assert_eq!(over(Rgba(255, 255, 255, 0), Rgba::rgb(10, 20, 30)), Rgba::rgb(10, 20, 30));
        assert_eq!(over(Rgba(255, 255, 255, 255), Rgba::rgb(10, 20, 30)), Rgba::rgb(255, 255, 255));
        // The reported bug: white on Lime's yellow-green accent pill.
        let t = tokens_for(Look::Lime, true);
        assert!(contrast(Rgba::rgb(255, 255, 255), t.accent_fill) < 1.5);
        assert!(contrast(t.on(t.accent_fill), t.accent_fill) >= 7.0);
        // The look's own inks come first.
        assert_eq!(t.on(t.accent_fill), t.bg);
        assert_eq!(tokens_for(Look::Bento, false).on(tokens_for(Look::Bento, false).alt), tokens_for(Look::Bento, false).panel);
    }

    /// Text draw calls whose colour argument is fixed ink (a literal, a
    /// `white` / `black` value, the bright graphic heat colours) or the
    /// non-text `off` token. Fixed ink ignores the fill and the look under
    /// it, which is how white-on-yellow happened. Use the look's text tokens,
    /// `Tokens::on` / `on_over` for text on a fill, or `Tokens::legible` for
    /// text in a metric / tier / user colour.
    #[test]
    fn no_fixed_text_ink() {
        use std::path::{Path, PathBuf};
        // Justified exceptions: (file, fragment of the colour argument).
        const ALLOW: &[(&str, &str)] = &[
            // Renders a white coverage mask onto a clear canvas; not seen as text.
            ("achievements/ui.rs", "Rgba(255, 255, 255, 255)"),
        ];
        let here = Path::new(file!());
        let src: PathBuf = if here.is_absolute() {
            here.parent().unwrap().to_path_buf()
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR")).join(here).parent().unwrap().to_path_buf()
        };
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&src, &mut files);
        assert!(files.len() > 20, "found only {} sources under {}", files.len(), src.display());
        // The five 2.32 looks, their hook table and the flyout are part of the scan, so a look builder who
        // writes a fixed ink in a `.text(` call fails here.
        for want in ["looks/mod.rs", "looks/lime_up.rs", "looks/tactile_up.rs", "looks/bento_up.rs", "looks/hud.rs", "looks/flash.rs", "flyout.rs"] {
            assert!(files.iter().any(|f| f.strip_prefix(&src).is_ok_and(|r| r.to_string_lossy().replace('\\', "/") == want)), "{want} is not scanned");
        }
        let calls = [".text(", ".text_right(", ".text_center(", ".numeral(", ".numeral_center(", ".text_wrap(", "text_c(", "text_mid("];
        let banned = ["Rgba(", "Rgba::rgb(", "hx(", "hxa(", "white", "black", "WHITE", "BLACK", "C_WARN", "C_CRIT"];
        let mut bad = Vec::new();
        let mut seen = 0;
        for f in &files {
            let rel = f.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
            let s = std::fs::read_to_string(f).unwrap();
            let b = s.as_bytes();
            for call in calls {
                let mut from = 0;
                while let Some(i) = s[from..].find(call) {
                    let at = from + i;
                    from = at + call.len();
                    // Skip definitions (`fn text_c(`) and longer names (`foo_text_c(`).
                    let before = &s[..at];
                    if before.trim_end().ends_with("fn") || (!call.starts_with('.') && at > 0 && (b[at - 1].is_ascii_alphanumeric() || b[at - 1] == b'_')) {
                        continue;
                    }
                    // The argument list, to its matching parenthesis.
                    if at > 0 && b[at - 1] == b'"' {
                        continue; // the pattern itself, quoted
                    }
                    let open = at + call.len() - 1;
                    let (mut depth, mut end, mut last) = (0i32, 0, open + 1);
                    let (mut k, mut in_str) = (open, false);
                    while k < b.len() {
                        let ch = b[k];
                        if in_str {
                            if ch == b'\\' {
                                k += 1;
                            } else if ch == b'"' {
                                in_str = false;
                            }
                        } else if ch == b'"' {
                            in_str = true;
                        } else if ch == b'\'' && k + 2 < b.len() && b[k + 2] == b'\'' {
                            k += 2; // a char literal such as '('
                        } else if b"([{".contains(&ch) {
                            depth += 1;
                        } else if b")]}".contains(&ch) {
                            depth -= 1;
                            if depth == 0 {
                                end = k;
                                break;
                            }
                        } else if ch == b',' && depth == 1 {
                            last = k + 1;
                        }
                        k += 1;
                    }
                    if end <= last {
                        continue;
                    }
                    let arg = s[last..end].trim();
                    if arg.is_empty() || s[open + 1..end].matches(',').count() < 2 {
                        continue; // not a draw call (e.g. `Reason::text()`)
                    }
                    seen += 1;
                    let fixed = banned.iter().any(|w| {
                        arg.match_indices(w).any(|(p, _)| {
                            let ab = arg.as_bytes();
                            let pre = p == 0 || !(ab[p - 1].is_ascii_alphanumeric() || ab[p - 1] == b'_');
                            let q = p + w.len();
                            let post = w.ends_with('(') || q >= ab.len() || !(ab[q].is_ascii_alphanumeric() || ab[q] == b'_');
                            pre && post
                        })
                    });
                    let off = arg.ends_with(".off") || arg.contains(".off)") || arg.contains(".off }");
                    if (fixed || off) && !ALLOW.iter().any(|(af, frag)| *af == rel && arg.contains(frag)) {
                        let line = s[..at].matches('\n').count() + 1;
                        bad.push(format!("src/{rel}:{line}: text colour `{arg}`"));
                    }
                }
            }
        }
        assert!(seen > 200, "the scan found only {seen} text calls; is the pattern still right?");
        assert!(bad.is_empty(), "{} text draw calls use fixed ink or `off`:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn picked_transitions() {
        assert_eq!(Look::Lime.transition(), (Transition::Boot, 0.550));
        assert_eq!(Look::Tactile.transition(), (Transition::Flap, 0.813));
        assert_eq!(Look::Bento.transition(), (Transition::Splash, 0.406));
        assert_eq!([Look::Lime.bt_layout(), Look::Tactile.bt_layout(), Look::Bento.bt_layout()], [0, 1, 2]);
    }

    /// The original three looks are untouched by the 2.32 work: every token of both modes, as text, hashes
    /// to the value it had at 2.31.0. (Change a colour on purpose: run this, copy the new value.)
    #[test]
    fn original_looks_tokens_are_byte_identical_to_2_31() {
        let mut dump = String::new();
        for l in [Look::Lime, Look::Tactile, Look::Bento] {
            for dark in [false, true] {
                dump.push_str(&format!("{:?}\n", tokens_for(l, dark)));
            }
        }
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in dump.bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
        assert_eq!(h, 0xee35_9568_afe4_110e, "the Lime / Tactile / Bento tokens changed:\n{dump}");
        // And the old looks still use the old numerals, bars and transitions.
        for l in [Look::Lime, Look::Tactile, Look::Bento] {
            let t = tokens_for(l, true);
            assert_eq!((t.numerals.base(), t.bars.base()), (t.numerals, t.bars), "{l:?} uses a base numeral and bar");
            assert!(!l.is_new());
        }
    }
}
