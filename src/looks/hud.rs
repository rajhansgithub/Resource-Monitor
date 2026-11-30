//! Signal HUD (`hud`). Prototype: design-lab/02-signal-hud (v4).
//!
//! A flight display: bone-white paper (light) or night glass (dark), one signal orange, Azeret Mono
//! text and Saira Condensed numbers, reticle brackets, crosshairs, a scan sweep. Square everything.
//!
//! One signal orange on bone paper or night glass: hatched empty tracks with a solid signal bar,
//! tick rings, contour charts with a crosshair locked on a spike, bracket corners on panels and
//! controls, a scan line for the page change, and the incident as a CRIT-tagged target dossier.
//!
//! Where things live (`hud/`): `gauges` (numeral, meter, ring, spark), `control`, `decor`,
//! `trans` (page change), `fly` (incident flyout, unlock toast), `prim` (hatch, brackets, fonts).

mod control;
mod decor;
mod fly;
mod gauges;
mod prim;
mod trans;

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

/// The sound palette of the prototype: dry clicks, FM chirps, a low thud for "off", a two step
/// lock tone and a swell for the page change. All short (under 600 ms).
fn sounds(ev: SoundEvent) -> &'static [Voice] {
    const CLICK: [Voice; 2] = [Voice::tone(Wave::Noise, 1.0, 0.0, 22, 0.30).lowpass(3200.0), Voice::tone(Wave::Sine, 1300.0, 600.0, 26, 0.22)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Noise, 1.0, 0.0, 26, 0.20).lowpass(3000.0), Voice::tone(Wave::Sine, 900.0, 1500.0, 70, 0.26).at(20).fm(2.0, 0.35)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Sine, 170.0, 55.0, 120, 0.55), Voice::tone(Wave::Noise, 1.0, 0.0, 26, 0.20).lowpass(600.0)];
    const PAGE: [Voice; 2] = [
        Voice { attack_ms: 140, ..Voice::tone(Wave::Noise, 1.0, 0.0, 420, 0.38).lowpass(380.0) },
        Voice { attack_ms: 60, ..Voice::tone(Wave::Sine, 62.0, 42.0, 380, 0.30) },
    ];
    const LOCK: [Voice; 2] = [Voice::tone(Wave::Square, 1320.0, 0.0, 60, 0.12).lowpass(4500.0), Voice::tone(Wave::Square, 1980.0, 0.0, 95, 0.12).at(75).lowpass(4500.0)];
    const ERR: [Voice; 2] = [Voice::tone(Wave::Square, 180.0, 170.0, 90, 0.18).lowpass(900.0), Voice::tone(Wave::Square, 160.0, 150.0, 120, 0.18).at(120).lowpass(900.0)];
    const INCIDENT: [Voice; 2] = [Voice::tone(Wave::Sine, 880.0, 0.0, 440, 0.30), Voice::tone(Wave::Sine, 1175.0, 0.0, 420, 0.26).at(110)];
    const UNLOCK: [Voice; 4] = [
        Voice::tone(Wave::Sine, 880.0, 0.0, 400, 0.26),
        Voice::tone(Wave::Sine, 1175.0, 0.0, 400, 0.26).at(100),
        Voice::tone(Wave::Sine, 1760.0, 0.0, 380, 0.22).at(220),
        Voice::tone(Wave::Noise, 1.0, 0.0, 14, 0.14).at(220).lowpass(6000.0),
    ];
    const SNOOZE: [Voice; 1] = [Voice::tone(Wave::Sine, 1300.0, 420.0, 115, 0.26).fm(2.0, 0.25)];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Page => &PAGE,
        SoundEvent::Confirm => &LOCK,
        SoundEvent::Error => &ERR,
        SoundEvent::Incident => &INCIDENT,
        SoundEvent::Unlock => &UNLOCK,
        SoundEvent::Snooze => &SNOOZE,
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    transition_frame: trans::frame,
    numeral: gauges::numeral,
    meter: gauges::meter,
    ring: gauges::ring,
    spark: gauges::spark,
    control: control::control,
    decor: decor::decor,
    widget: WidgetStyle { radius: Some(0), value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: Some(0), look_rings: true },
    flyout_size: fly::SIZE,
    item: fly::item,
    flyout: fly::flyout,
    unlock: fly::unlock,
    coin_fx: CoinFx::new(FxKind::Hud, 0.45, 0xFF5A1F, 1.0),
    // `hud` of icon-kit.js: thin square strokes, empty cells as outlines, bracket ticks round the glyph.
    icons: Some(IconPreset { stroke: 0.8, steps: false, corner: 0.0, glow: 0.0, ghost: true, brackets: true, scan: false }),
    sounds,
    ..Kit::family(tokens, (Transition::Hud, 0.560))
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::{contrast, over, MIN_TEXT};

    /// Every text of the dossier sits on a plate whose pair is checked here, in both modes.
    #[test]
    fn dossier_inks_are_readable() {
        for dark in [true, false] {
            let t = tokens(dark);
            let on = |n: &str, ink: crate::render::Rgba, plate: crate::render::Rgba| {
                let c = contrast(over(ink, over(plate, t.bg)), over(plate, t.bg));
                assert!(c >= MIN_TEXT, "{} (dark {dark}): {n} = {c:.2}", "hud");
            };
            // The strip, its tag, the snoozed tag, the peak tag.
            on("alt_fg on alt", t.alt_fg, t.alt);
            on("alt_dim on alt", t.alt_dim, t.alt);
            on("on_accent on accent_fill", t.on_accent, t.accent_fill);
            on("bg on dim (snoozed tag)", t.bg, t.dim);
            // Buttons: label inks on the plate in rest and pressed states.
            for plate in [t.panel, t.raised] {
                on("fg on button", t.fg, plate);
                on("accent on button", t.accent, plate);
                on("dim on button", t.dim, plate);
            }
            // The chart plate and the axis labels on it, the avatar.
            on("dim on well", t.dim, t.well);
            on("accent on well", t.accent, t.well);
            on("accent on raised", t.accent, t.raised);
            // Level number and texts of the unlock toast on the card.
            on("accent on panel", t.accent, t.panel);
            on("fg on panel", t.fg, t.panel);
            on("dim on panel", t.dim, t.panel);
        }
    }

    /// The dossier's own rows fit under the layout of `flyout::layout` at every DPI: the ticks sit
    /// between the buttons and the bottom strip of the timer rect.
    #[test]
    fn dossier_fits_the_flyout_layout() {
        let (we, he) = fly::SIZE;
        assert_eq!(crate::looks::flyout_size(Look::Hud), (we, he));
        for dpi in [96u32, 120, 144, 168, 192, 288] {
            let s = dpi as f32 / 96.0;
            let (w, h) = ((we as f32 * s).round() as i32, (he as f32 * s).round() as i32);
            let l = crate::flyout::layout(w, h, s);
            let ticks_b = l.open.b + prim::px(11.0, s) + prim::px(10.0, s);
            assert!(ticks_b < l.timer.t, "{dpi}: ticks end at {ticks_b}, timer starts at {}", l.timer.t);
            // The head row (icon box and headline) starts below the 30 px strip and ends above the chart.
            let y0 = prim::px(30.0, s) + prim::px(6.0, s);
            assert!(y0 < l.head.b && l.head.b <= l.spark.t, "{dpi}");
            // The close hit area is wide enough for the X on the strip.
            assert!(l.close.w() >= prim::px(24.0, s) - 1);
        }
    }

    #[test]
    fn instruments_are_the_looks_own() {
        let t = tokens(true);
        assert_eq!((t.numerals, t.bars), (Numerals::Hud, Bars::Hud));
        assert_eq!((t.r_card, t.r_ctl, t.r_widget), (0, 0, 0), "square everything");
        assert!(KIT.icons.is_some_and(|i| i.brackets && i.ghost && !i.steps));
        assert!(!KIT.widget.ghosts);
    }
}
