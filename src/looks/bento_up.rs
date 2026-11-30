//! Warm Bento Upgraded (`bento_up`). Prototype: design-lab/03-warm-bento (v4).
//!
//! Squishy tiles on a warm greige ground: Bricolage Grotesque display numbers, Figtree body, white
//! and black compartments, yellow accent, springy pop on press.
//!
//! Built so far: tokens, faces, coin fx (soft posterise + warm rim). Everything else starts from
//! Warm Bento (`Kit::family`); hooks to fill in:
//!   numeral / meter / ring / spark  : display numerals with small units, liquid pills, smooth rings
//!   control / decor                 : squishy buttons (spring), compartment tiles, soft sheen
//!   transition_frame                : curved splash and its spring settle (`transition_dy`)
//!   widget / popup / icons          : widget + popup style, `bento` icon preset (real liquid)
//!   flyout / unlock                 : incident as a tile that pops; unlock as a yellow tile + coin
//!   sounds                          : soft sine pops and a marimba-ish win

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    let look = Look::BentoUp;
    if dark {
        Tokens {
            look,
            dark,
            bg: hx(0x1D1A17),
            panel: hx(0x2D2925),
            raised: hx(0x38332E),
            raised2: hx(0x413B35),
            well: hx(0x25211E),
            border: hxa(0xFFFFFF, 0x17),
            border2: hxa(0xFFFFFF, 0x26),
            fg: hx(0xF3EEE6),
            dim: hx(0xB6AD9F),
            off: hx(0x6B655C),
            accent: hx(0xF5C842),
            accent_fill: hx(0xF5C842),
            on_accent: hx(0x1B1815),
            good: hx(0x74DBA0),
            warn: hx(0xFF9A5C),
            crit: hx(0xFF7479),
            track: hx(0x413B35),
            lcd: hx(0x2D2925),
            lcd_ink: hx(0xF3EEE6),
            lcd_ghost: hxa(0xF3EEE6, 0x10),
            alt: hx(0xF3EEE6),
            alt_fg: hx(0x1B1815),
            alt_dim: hx(0x6B655C),
            r_card: 24,
            r_ctl: 999,
            r_widget: 14,
            numerals: Numerals::DisplayUp,
            bars: Bars::PillUp,
            caps: false,
        }
    } else {
        Tokens {
            look,
            dark,
            bg: hx(0xE6E1DA),
            panel: hx(0xFFFFFF),
            raised: hx(0xF2EEE7),
            raised2: hx(0xE9E4DB),
            well: hx(0xE9E4DB),
            border: hxa(0x1B1815, 0x1A),
            border2: hxa(0x1B1815, 0x2E),
            fg: hx(0x1B1815),
            dim: hx(0x5A5247),
            off: hx(0xB1AA9F),
            accent: hx(0x7A5800),
            accent_fill: hx(0xF5C842),
            on_accent: hx(0x1B1815),
            good: hx(0x17703D),
            warn: hx(0xA8400A),
            crit: hx(0xB82A31),
            track: hx(0xE9E4DB),
            lcd: hx(0xFFFFFF),
            lcd_ink: hx(0x1B1815),
            lcd_ghost: hxa(0x1B1815, 0x0C),
            alt: hx(0x1B1815),
            alt_fg: hx(0xF6F1E8),
            alt_dim: hx(0xAAA194),
            r_card: 24,
            r_ctl: 999,
            r_widget: 14,
            numerals: Numerals::DisplayUp,
            bars: Bars::PillUp,
            caps: false,
        }
    }
}

fn faces(base: Faces, bundled: bool) -> Faces {
    if !bundled {
        return base;
    }
    use crate::fonts::{BRIC, FIG};
    // Body in Figtree, headlines and big numbers in Bricolage Grotesque (display optical size).
    Faces { ui: FIG, display: BRIC, num: BRIC, lcd: BRIC, title_weight: 700, num_weight: 700, ..base }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // Soft sine pops, a little rubbery.
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Sine, 520.0, 320.0, 60, 0.4).lowpass(2400.0)];
    const ON: [Voice; 1] = [Voice::tone(Wave::Sine, 380.0, 760.0, 90, 0.4).lowpass(2600.0)];
    const OFF: [Voice; 1] = [Voice::tone(Wave::Sine, 600.0, 300.0, 90, 0.4).lowpass(2600.0)];
    const UNLOCK: [Voice; 4] = [
        Voice::tone(Wave::Sine, 523.0, 0.0, 160, 0.3),
        Voice::tone(Wave::Sine, 659.0, 0.0, 160, 0.3).at(90),
        Voice::tone(Wave::Sine, 784.0, 0.0, 160, 0.3).at(180),
        Voice::tone(Wave::Sine, 1047.0, 0.0, 320, 0.3).at(270),
    ];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Unlock => &UNLOCK,
        e => default_sounds(e),
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: false,
    controls: ControlStyle { row_h: 36, button_h: 36, chip_h: 24, press_dy: 0 },
    coin_fx: CoinFx::new(FxKind::Bento, 0.40, 0xFFB36B, 1.0),
    sounds,
    ..Kit::family(tokens, (Transition::BentoUp, 0.406))
};
