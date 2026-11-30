//! Tactile Hardware Upgraded (`tactile_up`). Prototype: design-lab/05-tactile-hardware (v4),
//! themes "porcelain" (light) and "graphite" (dark).
//!
//! A bench instrument: faceplates with screws, a printer slot, silkscreen labels, keycaps that move
//! when pressed, amber LCD glass. Big values use the pixel LCD face (VT323, 28 px and up only).
//!
//! Files (all of this look is in `tactile_up/`):
//!   gfx     : gradients, bevels, screws, hazard stripes, cached fonts
//!   parts   : numeral (amber LCD glass, VT323 from 28 px, plain mono under), meter (VU ladder),
//!             ring (lamp segments), spark (scope glass), controls (keycap, lever switch, fader,
//!             recessed field, tag, row, faceplate card)
//!   decor   : rack ears, nav seam, card bevels + screws, widget rivets, popup / flyout plates
//!   flap    : the split-flap page recall
//!   fly     : incident flyout (printed receipt from a faceplate slot, torn edge, feed counter,
//!             guarded hold-to-end key) and the unlock plate with the coin in a knob bay

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

mod decor;
mod flap;
mod fly;
mod gfx;
mod parts;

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
    // Archivo Narrow for labels, body and titles; JetBrains Mono for every value and code (full
    // contrast at small sizes); the pixel LCD face only for numerals of 28 px and more.
    use crate::fonts::{LCD, MONO, NARROW};
    Faces { ui: NARROW, display: NARROW, mono: MONO, num: MONO, lcd: LCD, title_weight: 700, num_weight: 600 }
}

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // The prototype's palette: soft triangle ticks, relay clicks, key thunks, a printer ratchet.
    const CLICK: [Voice; 2] = [Voice::tone(Wave::Tri, 780.0, 520.0, 50, 0.32), Voice::tone(Wave::Noise, 0.0, 0.0, 12, 0.14).lowpass(6000.0)];
    const ON: [Voice; 2] = [Voice::tone(Wave::Noise, 0.0, 0.0, 10, 0.3).lowpass(4200.0), Voice::tone(Wave::Tri, 420.0, 560.0, 70, 0.34).at(3)];
    const OFF: [Voice; 2] = [Voice::tone(Wave::Noise, 0.0, 0.0, 10, 0.28).lowpass(3000.0), Voice::tone(Wave::Tri, 300.0, 200.0, 70, 0.34).at(3)];
    const PAGE: [Voice; 5] = [
        Voice::tone(Wave::Noise, 0.0, 0.0, 12, 0.24).lowpass(4500.0),
        Voice::tone(Wave::Noise, 0.0, 0.0, 12, 0.2).lowpass(4000.0).at(26),
        Voice::tone(Wave::Noise, 0.0, 0.0, 12, 0.22).lowpass(5000.0).at(52),
        Voice::tone(Wave::Noise, 0.0, 0.0, 12, 0.18).lowpass(4200.0).at(84),
        Voice::tone(Wave::Sine, 170.0, 110.0, 80, 0.22),
    ];
    const OK: [Voice; 3] = [
        Voice::tone(Wave::Square, 200.0, 60.0, 160, 0.3).lowpass(1800.0),
        Voice::tone(Wave::Noise, 0.0, 0.0, 100, 0.2).lowpass(1400.0),
        Voice::tone(Wave::Tri, 900.0, 500.0, 50, 0.16).at(90),
    ];
    const ERR: [Voice; 2] = [Voice::tone(Wave::Square, 190.0, 120.0, 150, 0.2).lowpass(1500.0), Voice::tone(Wave::Noise, 0.0, 0.0, 30, 0.14).lowpass(1200.0)];
    const INC: [Voice; 8] = [
        Voice::tone(Wave::Sine, 880.0, 0.0, 380, 0.3),
        Voice::tone(Wave::Sine, 1175.0, 0.0, 340, 0.26).at(110),
        Voice::tone(Wave::Noise, 0.0, 0.0, 14, 0.14).lowpass(3500.0).at(180),
        Voice::tone(Wave::Noise, 0.0, 0.0, 14, 0.14).lowpass(3800.0).at(240),
        Voice::tone(Wave::Noise, 0.0, 0.0, 14, 0.14).lowpass(3300.0).at(300),
        Voice::tone(Wave::Noise, 0.0, 0.0, 14, 0.14).lowpass(3900.0).at(360),
        Voice::tone(Wave::Noise, 0.0, 0.0, 14, 0.14).lowpass(3400.0).at(420),
        Voice::tone(Wave::Saw, 150.0, 110.0, 400, 0.05).lowpass(900.0),
    ];
    const WIN: [Voice; 5] = [
        Voice::tone(Wave::Sine, 880.0, 0.0, 420, 0.28),
        Voice::tone(Wave::Sine, 1175.0, 0.0, 400, 0.26).at(110),
        Voice::tone(Wave::Sine, 1568.0, 0.0, 420, 0.2).at(230),
        Voice::tone(Wave::Square, 220.0, 70.0, 130, 0.2).lowpass(1700.0).at(60),
        Voice::tone(Wave::Noise, 0.0, 0.0, 80, 0.12).lowpass(1500.0).at(60),
    ];
    const SNZ: [Voice; 2] = [Voice::tone(Wave::Tri, 620.0, 420.0, 130, 0.26), Voice::tone(Wave::Noise, 0.0, 0.0, 10, 0.16).lowpass(3500.0)];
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
    caps: true,
    transition_frame: flap::frame,
    numeral: parts::numeral,
    meter: parts::meter,
    ring: parts::ring,
    spark: parts::spark,
    control: parts::control,
    item: decor::item,
    controls: ControlStyle { row_h: 34, button_h: 34, chip_h: 24, press_dy: 2 },
    decor: decor::decor,
    widget: WidgetStyle { radius: Some(6), value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: Some(8), look_rings: true },
    flyout_size: fly::SIZE,
    flyout_layout: fly::layout,
    flyout: fly::flyout,
    unlock: fly::unlock,
    coin_fx: CoinFx::new(FxKind::Tactile, 0.40, 0xFFB36B, 3.0),
    // Silkscreen pictograms: heavier square-capped strokes, stepped LCD cells, a lamp glow.
    icons: Some(IconPreset { stroke: 1.2, steps: true, corner: 0.28, glow: 2.5, ghost: false, brackets: false, scan: false }),
    sounds,
    ..Kit::family(tokens, (Transition::TactileUp, 0.813))
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::flyout::Btn;
    use crate::look::{contrast, over, MIN_TEXT};

    #[test]
    fn flyout_layout_fits_every_dpi_and_keeps_keys_apart() {
        for dpi in [96u32, 120, 144, 192, 288] {
            let scale = dpi as f32 / 96.0;
            let (w, h) = ((fly::SIZE.0 as f32 * scale).round() as i32, (fly::SIZE.1 as f32 * scale).round() as i32);
            let l = fly::layout(w, h, scale).expect("its own layout");
            let inside = |r: Rect| r.l >= 0 && r.t >= 0 && r.r <= w && r.b <= h && !r.is_empty();
            for b in [Btn::Open, Btn::Snooze, Btn::End, Btn::Close] {
                assert!(inside(l.rect(b)), "{dpi}: {b:?} {:?} outside {w}x{h}", l.rect(b));
                assert!(l.rect(b).h() as f32 >= 24.0 * scale - 1.0, "{dpi}: {b:?} too short");
            }
            for b in [Btn::Open, Btn::Snooze, Btn::End] {
                assert!(l.rect(b).h() as f32 >= 32.0 * scale - 1.0, "{dpi}: {b:?} under 32 epx");
            }
            assert!(l.open.r < l.snooze.l && l.snooze.r < l.end.l, "{dpi}: keys touch");
            // The keys do not run into the close key or the header text.
            assert!(l.end.t > l.close.b && l.head.r <= l.close.l, "{dpi}: header overlaps");
            // The ladder sits between the header and the keys.
            assert!(l.timer.t >= l.close.b && l.timer.b <= l.open.t, "{dpi}: ladder out of place");
            // The paper starts under the faceplate and fits the window.
            assert!(l.spark.t > l.end.b && inside(l.spark) && inside(l.times) && inside(l.culprit));
            // Every hit lands on its own key.
            for b in [Btn::Open, Btn::Snooze, Btn::End, Btn::Close] {
                let r = l.rect(b);
                assert_eq!(l.hit((r.l + r.r) / 2, (r.t + r.b) / 2), Some(b));
            }
        }
    }

    #[test]
    fn receipt_ink_is_readable_in_both_modes() {
        for dark in [true, false] {
            let tk = tokens(dark);
            let (paper, ink, dim) = gfx::paper_cols(&tk);
            for (n, c) in [("ink", ink), ("second ink", dim)] {
                assert!(contrast(c, paper) >= MIN_TEXT, "{dark}: {n} on paper = {:.2}", contrast(c, paper));
            }
            // The LCD glass and its ink, the key legends on both caps, the tone stripes on paper.
            assert!(contrast(tk.lcd_ink, over(tk.lcd, tk.bg)) >= MIN_TEXT);
            let (top, bot) = gfx::cap_colors(&tk);
            for cap in [top, bot] {
                assert!(contrast(tk.on(cap), over(cap, tk.panel)) >= MIN_TEXT, "{dark}: key legend");
            }
            assert!(contrast(tk.on(crate::look::hx(0xa52610)), crate::look::hx(0xa52610)) >= MIN_TEXT, "{dark}: red key legend");
            // Item cards: the tone stripe is printed on a dark tick in dark mode (its colours are light).
            let under = if dark { ink } else { paper };
            for tone in [tk.good, tk.warn, tk.crit, tk.accent] {
                assert!(contrast(tone, under) >= 3.0, "{dark}: tone stripe on its ground");
            }
        }
    }

    #[test]
    fn the_pixel_face_is_for_big_numerals_only() {
        assert!(parts::LCD_MIN_PX >= 26.0, "VT323 only from about 28 px");
        assert_eq!(KIT.faces as usize, faces as usize);
        let f = faces(Faces { ui: "a", display: "a", mono: "a", num: "a", lcd: "a", title_weight: 400, num_weight: 400 }, true);
        // Values and code stay in the monospace face; labels are Archivo Narrow.
        assert_eq!((f.num, f.mono, f.ui, f.lcd), (crate::fonts::MONO, crate::fonts::MONO, crate::fonts::NARROW, crate::fonts::LCD));
    }

    #[test]
    fn kit_is_filled_in() {
        assert!(KIT.coin_fx.kind == FxKind::Tactile && KIT.coin_fx.amount > 0.3 && KIT.coin_fx.amount <= 0.5);
        assert!(KIT.icons.is_some_and(|i| i.steps && i.glow > 0.0));
        assert!(KIT.controls.button_h >= 32 && KIT.controls.row_h >= 32);
        assert!(!KIT.widget.ghosts && KIT.widget.value_px >= 12 && KIT.widget.label_px >= 9);
        assert!(KIT.flyout_size.0 >= 340 && KIT.flyout_size.1 >= 400);
    }
}
