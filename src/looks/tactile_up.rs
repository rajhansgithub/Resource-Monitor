//! Tactile Hardware Upgraded (`tactile_up`). Prototype: design-lab/05-tactile-hardware (v4),
//! themes "porcelain" (light) and "graphite" (dark).
//!
//! A bench instrument: faceplates with screws, a printer slot, silkscreen labels, keycaps that move
//! when pressed, amber LCD glass. Big values use the pixel LCD face (VT323, 28 px and up only).
//!
//! Built so far: tokens, faces, coin fx (warm tungsten grade). Everything else starts from Tactile
//! Hardware (`Kit::family`); hooks to fill in:
//!   numeral / meter / ring / spark  : LCD glass numerals, VU ladders, segmented rings
//!   control / decor                 : keycap buttons (`controls.press_dy`), screws, faceplate bevel,
//!                                     printer slot, silkscreen rules
//!   transition_frame                : split-flap recall
//!   widget / popup / icons          : widget + popup style, `tactile` icon preset (LCD segments)
//!   flyout / unlock                 : incident as a printed receipt from the slot; unlock as a plate
//!   sounds                          : relay clicks, key thunks, printer ratchet

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    let look = Look::TactileUp;
    if dark {
        // graphite
        Tokens {
            look,
            dark,
            bg: hx(0x232528),
            panel: hx(0x3B3D41),
            raised: hx(0x44474B),
            raised2: hx(0x4A4E53),
            well: hx(0x222427),
            border: hx(0x2B2D30),
            border2: hx(0x141516),
            fg: hx(0xF1ECE0),
            dim: hx(0xD3CEC1),
            off: hx(0x6B6E72),
            accent: hx(0xFFA27A),
            accent_fill: hx(0xE8622C),
            on_accent: hx(0x1D1D1F),
            good: hx(0x93CB74),
            warn: hx(0xF0B54E),
            crit: hx(0xFFA095),
            track: hx(0x2D2F32),
            lcd: hx(0x120E0A),
            lcd_ink: hx(0xFFA43A),
            lcd_ghost: hxa(0xFFA43A, 0x13),
            alt: hx(0x141516),
            alt_fg: hx(0xF1ECE0),
            alt_dim: hx(0xA09B90),
            r_card: 8,
            r_ctl: 5,
            r_widget: 6,
            numerals: Numerals::LcdUp,
            bars: Bars::LadderUp,
            caps: true,
        }
    } else {
        // porcelain
        Tokens {
            look,
            dark,
            bg: hx(0xE9E1CF),
            panel: hx(0xF5EFE0),
            raised: hx(0xE6DEC9),
            raised2: hx(0xD9D0BA),
            well: hx(0xD9D0BA),
            border: hx(0xCBC1AA),
            border2: hx(0x9D947E),
            fg: hx(0x2B2620),
            dim: hx(0x4A4438),
            off: hx(0xA39A84),
            accent: hx(0x822603),
            accent_fill: hx(0xE8622C),
            on_accent: hx(0x1D1D1F),
            good: hx(0x3C6630),
            warn: hx(0x7A5200),
            crit: hx(0xA82A1F),
            track: hx(0xCFC5AD),
            lcd: hx(0x2A1B10),
            lcd_ink: hx(0xFFB347),
            lcd_ghost: hxa(0xFFB347, 0x14),
            alt: hx(0x2B2620),
            alt_fg: hx(0xF8F2E4),
            alt_dim: hx(0xA8A08C),
            r_card: 8,
            r_ctl: 5,
            r_widget: 6,
            numerals: Numerals::LcdUp,
            bars: Bars::LadderUp,
            caps: true,
        }
    }
}

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    // Silkscreen labels in Barlow Semi Condensed (as the prototype), values in JetBrains Mono, the
    // pixel LCD face only for numerals of 28 px and more.
    Faces { lcd: crate::fonts::LCD, ..base }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // A relay click and a keycap thunk.
    const CLICK: [Voice; 2] = [
        Voice::tone(Wave::Noise, 0.0, 0.0, 8, 0.4).lowpass(5000.0),
        Voice::tone(Wave::Sine, 190.0, 110.0, 40, 0.35).at(2),
    ];
    const ON: [Voice; 2] = [Voice::tone(Wave::Noise, 0.0, 0.0, 10, 0.4).lowpass(4200.0), Voice::tone(Wave::Sine, 240.0, 150.0, 55, 0.4).at(3)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Noise, 0.0, 0.0, 10, 0.35).lowpass(3000.0), Voice::tone(Wave::Sine, 170.0, 100.0, 55, 0.4).at(3)];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        e => default_sounds(e),
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    controls: ControlStyle { row_h: 32, button_h: 34, chip_h: 22, press_dy: 1 },
    coin_fx: CoinFx::new(FxKind::Tactile, 0.40, 0xFFB36B, 3.0),
    sounds,
    ..Kit::family(tokens, (Transition::TactileUp, 0.813))
};
