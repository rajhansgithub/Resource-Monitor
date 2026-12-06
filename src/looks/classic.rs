//! Default (`Look::Classic`, settings key `default`): the clean Windows 11 look the app had before
//! the looks arrived in 2.22 (the v2.17 tray popup: dark rounded cards, 240° ring dials, mirror
//! charts, 14-day bars, the TOP list), brought back in 2.37 and made the default look.
//!
//! It is not one of the 2.32 looks (`Look::is_new` is false): every surface takes the original
//! looks' code paths, family Warm Bento (plain numbers, pill bars, smooth rings, sentence case),
//! with the old palette instead of Bento's greige and yellow. What this file adds on top:
//!   tokens       : the old neutral greys (dark) and the eggshell light theme, Windows 11 blue accent
//!   faces        : Segoe UI Variable (Text for body, Display for titles and big numbers) through
//!                  DirectWrite; Inter (bundled) where Segoe UI Variable is missing (Windows 10)
//!   transition   : the Windows 11 page entrance: the new page fades in and settles 24 epx up into
//!                  place, 300 ms, decelerate easing
//!   sounds       : quiet, soft sine ticks and chimes (UI sounds stay off unless turned on)
//!   widget/popup : no LED ghosts on the taskbar widget; the popup keeps the old 10 px cards and dials

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

pub fn tokens(dark: bool) -> Tokens {
    let look = Look::Classic;
    if dark {
        Tokens {
            look,
            dark,
            bg: hx(0x1C1C1C),
            panel: hx(0x272727),
            raised: hx(0x313131),
            raised2: hx(0x3A3A3A),
            well: hx(0x181818),
            border: hxa(0xFFFFFF, 0x14),
            border2: hxa(0xFFFFFF, 0x24),
            fg: hx(0xF2F2F2),
            dim: hx(0xADADAD),
            off: hx(0x5C5C5C),
            accent: hx(0x4CC2FF),
            accent_fill: hx(0x4CC2FF),
            on_accent: hx(0x000000),
            good: hx(0x6CCB5F),
            warn: hx(0xFCE100),
            crit: hx(0xFF99A4),
            track: hx(0x3A3A3A),
            lcd: hx(0x272727),
            lcd_ink: hx(0xF2F2F2),
            lcd_ghost: hxa(0xF2F2F2, 0x10),
            // Bento's inverted tile becomes a slightly lifted card (and the selected nav row).
            alt: hx(0x333333),
            alt_fg: hx(0xF2F2F2),
            alt_dim: hx(0xB4B4B4),
            r_card: 8,
            r_ctl: 4,
            r_widget: 8,
            numerals: Numerals::Display,
            bars: Bars::Pill,
            caps: false,
        }
    } else {
        Tokens {
            look,
            dark,
            bg: hx(0xEFEAE0),
            panel: hx(0xF8F4EA),
            raised: hx(0xEDE7DA),
            raised2: hx(0xE6E0D2),
            well: hx(0xE6E0D2),
            border: hxa(0x2A2620, 0x1A),
            border2: hxa(0x2A2620, 0x2E),
            fg: hx(0x2A2620),
            dim: hx(0x5C554A),
            off: hx(0xA39B8C),
            accent: hx(0x005FB8),
            accent_fill: hx(0x005FB8),
            on_accent: hx(0xFFFFFF),
            good: hx(0x0E6B0E),
            warn: hx(0x8A5000),
            crit: hx(0xB3261A),
            track: hx(0xE0D9CA),
            lcd: hx(0xF8F4EA),
            lcd_ink: hx(0x2A2620),
            lcd_ghost: hxa(0x2A2620, 0x0C),
            alt: hx(0xE6E0D2),
            alt_fg: hx(0x2A2620),
            alt_dim: hx(0x5C554A),
            r_card: 8,
            r_ctl: 4,
            r_widget: 8,
            numerals: Numerals::Display,
            bars: Bars::Pill,
            caps: false,
        }
    }
}

/// Segoe UI Variable when Windows has it (11), else the family's (bundled Inter).
fn faces(base: Faces, _bundled: bool) -> Faces {
    use std::sync::OnceLock;
    static SEGOE: OnceLock<Option<(&'static str, &'static str)>> = OnceLock::new();
    let seg = *SEGOE.get_or_init(|| {
        let text = crate::look::has_face("Segoe UI Variable Text")?;
        let display = crate::look::has_face("Segoe UI Variable Display").unwrap_or(text);
        Some((text, display))
    });
    match seg {
        Some((text, display)) => Faces { ui: text, display, num: display, lcd: display, mono: base.mono, title_weight: 600, num_weight: 600 },
        None => Faces { title_weight: 600, num_weight: 600, ..base },
    }
}

// ------------------------------------------------------------------ transition

const SLIDE_EPX: f32 = 24.0;
/// Share of the transition the fade takes; the slide uses all of it.
const FADE_SPAN: f32 = 0.55;

/// Windows 11 "decelerate": fast start, long soft landing.
fn decel(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(4)
}

/// The new page is drawn this far below its place, settling to 0.
fn dy(t: f32, scale: f32) -> Option<i32> {
    Some(((1.0 - decel(t)) * SLIDE_EPX * scale).round() as i32)
}

/// Old page fades out under the new one as it rises.
fn frame(f: &mut Frame, _tk: &Tokens) -> bool {
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 || f.old.len() != w * h || f.new.len() != w * h {
        return false;
    }
    let k = (decel(f.t / FADE_SPAN) * 256.0).round() as u32;
    let (rl, rt) = (f.region.l as usize, f.region.t as usize);
    for y in 0..h {
        let o = (rt + y) * f.stride + rl;
        let (old, new) = (&f.old[y * w..(y + 1) * w], &f.new[y * w..(y + 1) * w]);
        let dst = &mut f.buf[o..o + w];
        if k == 0 {
            dst.copy_from_slice(old);
        } else if k >= 256 {
            dst.copy_from_slice(new);
        } else {
            for ((d, a), b) in dst.iter_mut().zip(old).zip(new) {
                *d = crate::pagetrans::lerp(*a, *b, k);
            }
        }
    }
    true
}

// ------------------------------------------------------------------ sounds

/// Quiet and short: soft sine ticks, a two-note chime for the moments that matter.
fn sounds(ev: SoundEvent) -> &'static [Voice] {
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Sine, 1750.0, 1400.0, 14, 0.18).lowpass(4200.0)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Sine, 880.0, 0.0, 26, 0.16), Voice::tone(Wave::Sine, 1320.0, 0.0, 34, 0.16).at(24)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Sine, 1320.0, 0.0, 26, 0.14), Voice::tone(Wave::Sine, 880.0, 0.0, 34, 0.14).at(24)];
    const PAGE: [Voice; 2] = [Voice::tone(Wave::Noise, 0.0, 0.0, 90, 0.05).lowpass(1100.0), Voice::tone(Wave::Sine, 990.0, 1180.0, 50, 0.08)];
    const OK: [Voice; 2] = [Voice::tone(Wave::Sine, 1319.0, 0.0, 90, 0.2), Voice::tone(Wave::Sine, 1976.0, 0.0, 180, 0.16).at(80)];
    const ERR: [Voice; 1] = [Voice::tone(Wave::Sine, 330.0, 250.0, 130, 0.22).lowpass(1500.0)];
    const INC: [Voice; 2] = [Voice::tone(Wave::Sine, 1760.0, 0.0, 100, 0.18), Voice::tone(Wave::Sine, 1319.0, 0.0, 200, 0.18).at(110)];
    const WIN: [Voice; 3] = [
        Voice::tone(Wave::Sine, 1047.0, 0.0, 120, 0.18),
        Voice::tone(Wave::Sine, 1319.0, 0.0, 120, 0.18).at(90),
        Voice::tone(Wave::Sine, 1568.0, 0.0, 320, 0.18).at(180),
    ];
    const SNZ: [Voice; 1] = [Voice::tone(Wave::Sine, 760.0, 520.0, 110, 0.16)];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Page => &PAGE,
        SoundEvent::Confirm => &OK,
        SoundEvent::Error => &ERR,
        SoundEvent::Incident => &INC,
        SoundEvent::Unlock => &WIN,
        SoundEvent::Snooze => &SNZ,
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: false,
    transition_frame: frame,
    transition_dy: dy,
    widget: WidgetStyle { radius: None, value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: None, look_rings: false },
    sounds,
    ..Kit::family(tokens, (Transition::Classic, 0.300))
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entrance_starts_low_and_lands() {
        assert_eq!(dy(0.0, 1.0), Some(24));
        assert_eq!(dy(1.0, 2.0), Some(0));
        assert!(dy(0.5, 1.0).unwrap() < 3, "decelerate: most of the travel is done by half time");
    }

    #[test]
    fn default_is_the_classic_look_on_old_paths() {
        assert_eq!(Look::DEFAULT, Look::Classic);
        assert_eq!(Look::parse("default"), Some(Look::Classic));
        assert!(!Look::Classic.is_new());
        assert_eq!(Look::Classic.family(), Look::Bento);
        assert_eq!(Look::Classic.name(), "Default");
    }
}
