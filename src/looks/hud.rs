//! Signal HUD (`hud`). Prototype: design-lab/02-signal-hud (v4).
//!
//! A flight display: bone-white paper (light) or night glass (dark), one signal orange, Azeret Mono
//! text and Saira Condensed numbers, reticle brackets, crosshairs, a scan sweep. Square everything.
//!
//! Built so far: tokens, faces, coin fx (Sobel contours + ring ticks). Everything else starts from
//! Lime Terminal (`Kit::family`); hooks to fill in:
//!   numeral / meter / ring / spark  : condensed numerals, ticked bars, reticle rings, contour charts
//!   control / decor                 : bracket corners, crosshair ticks, dashed rules, scan sweep
//!   transition_frame                : reticle lock-on wipe
//!   widget / popup / icons          : widget + popup style, `hud` icon preset (thin, orange, brackets)
//!   flyout / unlock                 : incident as a target lock card; unlock as a lock-on + coin
//!   sounds                          : sonar pings, lock tones

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    let look = Look::Hud;
    if dark {
        Tokens {
            look,
            dark,
            bg: hx(0x0D0D0C),
            panel: hx(0x141413),
            raised: hx(0x1C1C1A),
            raised2: hx(0x262624),
            well: hx(0x090908),
            border: hxa(0xE8E6E1, 0x33),
            border2: hxa(0xE8E6E1, 0x4D),
            fg: hx(0xE8E6E1),
            dim: hx(0xB4B1A9),
            off: hx(0x57554F),
            accent: hx(0xFF7A47),
            accent_fill: hx(0xFF5A1F),
            on_accent: hx(0x0D0D0C),
            good: hx(0x7FD6A0),
            warn: hx(0xFFB340),
            crit: hx(0xFF6A52),
            track: hxa(0xE8E6E1, 0x33),
            lcd: hx(0x090908),
            lcd_ink: hx(0xFF7A47),
            lcd_ghost: hxa(0xFF7A47, 0x14),
            alt: hx(0xE8E6E1),
            alt_fg: hx(0x0D0D0C),
            alt_dim: hx(0x5B5850),
            r_card: 0,
            r_ctl: 0,
            r_widget: 0,
            numerals: Numerals::Hud,
            bars: Bars::Hud,
            caps: true,
        }
    } else {
        Tokens {
            look,
            dark,
            bg: hx(0xE8E6E1),
            panel: hx(0xF1EFEB),
            raised: hx(0xDFDCD5),
            raised2: hx(0xD3D0C8),
            well: hx(0xDCD9D2),
            border: hxa(0x1C1B19, 0x33),
            border2: hxa(0x1C1B19, 0x4D),
            fg: hx(0x1C1B19),
            dim: hx(0x45423C),
            off: hx(0x9A978F),
            accent: hx(0xB02F00),
            accent_fill: hx(0xFF5A1F),
            on_accent: hx(0x1C1B19),
            good: hx(0x1B6841),
            warn: hx(0x7F4E00),
            crit: hx(0xB42000),
            track: hxa(0x1C1B19, 0x33),
            lcd: hx(0x141413),
            lcd_ink: hx(0xFF7A47),
            lcd_ghost: hxa(0xFF7A47, 0x14),
            alt: hx(0x1C1B19),
            alt_fg: hx(0xE8E6E1),
            alt_dim: hx(0x96938B),
            r_card: 0,
            r_ctl: 0,
            r_widget: 0,
            numerals: Numerals::Hud,
            bars: Bars::Hud,
            caps: true,
        }
    }
}

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    use crate::fonts::{AZERET, SAIRA};
    // Mono for text and ids, condensed for headlines and numbers.
    Faces { ui: AZERET, display: SAIRA, mono: AZERET, num: SAIRA, lcd: SAIRA, title_weight: 600, num_weight: 500 }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // Sonar pings and lock tones.
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Sine, 1500.0, 0.0, 30, 0.3)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Sine, 1000.0, 0.0, 40, 0.28), Voice::tone(Wave::Sine, 1500.0, 0.0, 70, 0.28).at(45)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Sine, 1500.0, 0.0, 40, 0.28), Voice::tone(Wave::Sine, 1000.0, 0.0, 70, 0.28).at(45)];
    const INCIDENT: [Voice; 3] = [
        Voice::tone(Wave::Sine, 1200.0, 0.0, 90, 0.3),
        Voice::tone(Wave::Sine, 1200.0, 0.0, 90, 0.3).at(160),
        Voice::tone(Wave::Sine, 1200.0, 0.0, 90, 0.3).at(320),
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
    coin_fx: CoinFx::new(FxKind::Hud, 0.45, 0xFF5A1F, 1.0),
    sounds,
    ..Kit::family(tokens, (Transition::Hud, 0.550))
};
