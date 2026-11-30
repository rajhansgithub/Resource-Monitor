//! Lime Terminal Upgraded (`lime_up`). Prototype: design-lab/01-lime-terminal (v4).
//!
//! A terminal that grew up: charcoal panes with lime phosphor, Martian Mono everywhere, log rhythm
//! (one line = one row), a block cursor. Square corners, dot-matrix bars, LED numerals.
//!
//! Built so far: tokens (light + dark), faces, coin fx (lime phosphor map). Everything else starts
//! from Lime Terminal (`Kit::family`); fill the hooks of `KIT` below one at a time:
//!   numeral / meter / ring / spark  : LED numerals, dot bars, dot rings, dot-matrix history
//!   control / decor                 : panes with corner ticks, rules, cursor, log gutter
//!   transition_frame                : boot build-in (panes type in) and its reduced-motion fade
//!   widget / popup / icons          : taskbar widget and popup style, `lime` icon preset
//!   flyout / unlock                 : incident card as a terminal pane; unlock as a log line + coin
//!   sounds                          : square blips and key clicks (the prototype's palette)

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    let look = Look::LimeUp;
    if dark {
        Tokens {
            look,
            dark,
            bg: hx(0x101112),
            panel: hx(0x141618),
            raised: hx(0x1A1D1A),
            raised2: hx(0x232A1D),
            well: hx(0x0B0C0D),
            border: hx(0x2A3322),
            border2: hx(0x3F4C30),
            fg: hx(0xE3ECD0),
            dim: hx(0xA7B48F),
            off: hx(0x4F5A3C),
            accent: hx(0xC6F24E),
            accent_fill: hx(0xC6F24E),
            on_accent: hx(0x0B0C0D),
            good: hx(0xC6F24E),
            warn: hx(0xFFB340),
            crit: hx(0xFF6A58),
            track: hxa(0xE3ECD0, 0x1C),
            lcd: hx(0x0B0C0D),
            lcd_ink: hx(0xC6F24E),
            lcd_ghost: hxa(0xC6F24E, 0x14),
            alt: hx(0xC6F24E),
            alt_fg: hx(0x0B0C0D),
            alt_dim: hx(0x3B4A12),
            r_card: 2,
            r_ctl: 0,
            r_widget: 2,
            numerals: Numerals::TermUp,
            bars: Bars::TermUp,
            caps: true,
        }
    } else {
        Tokens {
            look,
            dark,
            bg: hx(0xE9ECE0),
            panel: hx(0xF6F8EE),
            raised: hx(0xEDF0E2),
            raised2: hx(0xDFE4D0),
            well: hx(0xDFE4D0),
            border: hx(0xC9D0B6),
            border2: hx(0xAEB798),
            fg: hx(0x13170B),
            dim: hx(0x586046),
            off: hx(0x939C7C),
            accent: hx(0x4C6A00),
            accent_fill: hx(0xC6F24E),
            on_accent: hx(0x0B0C0D),
            good: hx(0x4C6A00),
            warn: hx(0x8A5000),
            crit: hx(0xBA2A18),
            track: hxa(0x13170B, 0x21),
            lcd: hx(0x0B0C0D),
            lcd_ink: hx(0xC6F24E),
            lcd_ghost: hxa(0xC6F24E, 0x14),
            alt: hx(0x101112),
            alt_fg: hx(0xC6F24E),
            alt_dim: hx(0x8E9A78),
            r_card: 2,
            r_ctl: 0,
            r_widget: 2,
            numerals: Numerals::TermUp,
            bars: Bars::TermUp,
            caps: true,
        }
    }
}

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    use crate::fonts::TERM;
    Faces { ui: TERM, display: TERM, mono: TERM, num: TERM, lcd: TERM, title_weight: 700, num_weight: 300 }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // Square blips and a key-click: the terminal bell.
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Square, 1800.0, 1200.0, 14, 0.22).crush(6)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Square, 880.0, 0.0, 36, 0.2).crush(5), Voice::tone(Wave::Square, 1320.0, 0.0, 44, 0.2).crush(5).at(36)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Square, 1320.0, 0.0, 36, 0.2).crush(5), Voice::tone(Wave::Square, 880.0, 0.0, 44, 0.2).crush(5).at(36)];
    const PAGE: [Voice; 1] = [Voice::tone(Wave::Square, 440.0, 1760.0, 90, 0.16).crush(5)];
    const ERR: [Voice; 2] = [Voice::tone(Wave::Square, 200.0, 0.0, 90, 0.2).crush(4), Voice::tone(Wave::Square, 150.0, 0.0, 140, 0.2).crush(4).at(100)];
    const UNLOCK: [Voice; 4] = [
        Voice::tone(Wave::Square, 523.0, 0.0, 70, 0.2).crush(5),
        Voice::tone(Wave::Square, 659.0, 0.0, 70, 0.2).crush(5).at(70),
        Voice::tone(Wave::Square, 784.0, 0.0, 70, 0.2).crush(5).at(140),
        Voice::tone(Wave::Square, 1047.0, 0.0, 200, 0.2).crush(5).at(210),
    ];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Page => &PAGE,
        SoundEvent::Error => &ERR,
        SoundEvent::Unlock => &UNLOCK,
        e => default_sounds(e),
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    coin_fx: CoinFx::new(FxKind::Lime, 0.45, 0xC6F24E, 2.4),
    sounds,
    ..Kit::family(tokens, (Transition::LimeUp, 0.550))
};
