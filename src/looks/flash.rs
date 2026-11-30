//! Flash Protocol (`flash`). Prototype: design-lab/11-flash-protocol (v4).
//!
//! Stepped pixels, one electric green on black, giant cropped echo numerals, vertical labels,
//! orbit rings, a flooding view hue. Unbounded (numbers, titles), Archivo (labels, incl. condensed
//! and expanded) and IBM Plex Mono (text).
//!
//! The look commits to one world: light and dark are the same black glass (both modes map to it),
//! so Settings > Light / Dark changes nothing here. The tokens still pass the contrast tests.
//!
//! Built so far: tokens, faces, coin fx (CRT scanlines). Everything else starts from Lime
//! Terminal (`Kit::family`); hooks to fill in:
//!   numeral / meter / ring / spark  : stepped-pixel numerals, ramp bars, orbit rings, pixel charts
//!   control / decor                 : stepped corner masks (`--stp`), echo numerals, vertical labels
//!   transition_frame                : flood wipe in the view hue
//!   widget / popup / icons          : widget + popup style, `flash` icon preset (pixel-stepped)
//!   flyout / unlock                 : incident as a flash slab; unlock as a stepped slab + coin
//!   sounds                          : FM stabs, stutter noise, 8-bit arpeggios

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    Tokens {
        look: Look::Flash,
        dark,
        bg: hx(0x050505),
        panel: hx(0x0F0F0F),
        raised: hx(0x1A1A1A),
        raised2: hx(0x242424),
        well: hx(0x000000),
        border: hx(0x262626),
        border2: hx(0x3C3C3C),
        fg: hx(0xF2F2F2),
        dim: hx(0x9E9E9E),
        off: hx(0x3E3E3E),
        accent: hx(0x6EE600),
        accent_fill: hx(0x6EE600),
        on_accent: hx(0x050505),
        good: hx(0x6EE600),
        warn: hx(0xD8F53A),
        crit: hx(0xFF6A52),
        track: hxa(0xF2F2F2, 0x1F),
        lcd: hx(0x000000),
        lcd_ink: hx(0x6EE600),
        lcd_ghost: hxa(0x6EE600, 0x18),
        alt: hx(0x6EE600),
        alt_fg: hx(0x050505),
        alt_dim: hx(0x1D3B00),
        r_card: 0,
        r_ctl: 0,
        r_widget: 0,
        numerals: Numerals::Flash,
        bars: Bars::Flash,
        caps: true,
    }
}

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    use crate::fonts::{PLEX, UNB};
    // Plex Mono text, Unbounded titles and numbers (the condensed / expanded Archivo are for
    // labels: `fonts::ARCH_COND`, `fonts::ARCH_EXP`).
    Faces { ui: PLEX, display: UNB, mono: PLEX, num: UNB, lcd: UNB, title_weight: 700, num_weight: 800 }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // 8-bit stabs.
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Square, 1200.0, 600.0, 20, 0.22).crush(4)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Square, 600.0, 0.0, 30, 0.2).crush(4), Voice::tone(Wave::Square, 1200.0, 0.0, 50, 0.2).crush(4).at(30)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Square, 1200.0, 0.0, 30, 0.2).crush(4), Voice::tone(Wave::Square, 600.0, 0.0, 50, 0.2).crush(4).at(30)];
    const INCIDENT: [Voice; 3] = [
        Voice::tone(Wave::Saw, 330.0, 0.0, 80, 0.22).crush(4),
        Voice::tone(Wave::Saw, 330.0, 0.0, 80, 0.22).crush(4).at(110),
        Voice::tone(Wave::Saw, 495.0, 0.0, 200, 0.22).crush(4).at(220),
    ];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Incident => &INCIDENT,
        e => default_sounds(e),
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    coin_fx: CoinFx::new(FxKind::Crt, 0.40, 0xE5DC00, 2.4),
    sounds,
    ..Kit::family(tokens, (Transition::Flash, 0.500))
};
