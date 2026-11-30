//! Lime Terminal Upgraded (`lime_up`). Prototype: design-lab/01-lime-terminal (v4).
//!
//! A terminal that grew up: charcoal panes with lime phosphor, Martian Mono (squeezed to 84 % width,
//! the prototype's font-stretch; `fonts::TERMC`) everywhere, log rhythm (one line = one row), a block
//! cursor. Square corners.
//!
//!   dots.rs   : LED 5x7 dot-matrix numerals (>= 34 px lines), dot bars, dot rings, dot-matrix charts
//!   decor.rs  : pane corner ticks and title tabs, dot-grid glow behind pages, nav gutter ruler,
//!               button / field / row surfaces (bracketed commands, lime hairlines)
//!   trans.rs  : the page change is the prototype's dither dissolve (reduced motion: the shared fade)
//!   panes.rs  : incident flyout and unlock toast as terminal alert panes (title bar, log lines that
//!               type in, block-character history, `[hold] kill -9`, `$ auto-dismiss` countdown with a
//!               cursor), and the Insights incident item surface
//!   here      : tokens, faces, sounds (square blips and key clicks), widget / popup / icon presets

use super::*;
use crate::look::{hx, hxa, Bars, Numerals};

mod decor;
mod dots;
mod panes;
mod trans;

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
    use crate::fonts::TERMC as TERM;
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
    const INCIDENT: [Voice; 3] = [
        Voice::tone(Wave::Square, 880.0, 0.0, 70, 0.2).crush(5),
        Voice::tone(Wave::Square, 880.0, 0.0, 70, 0.2).crush(5).at(100),
        Voice::tone(Wave::Square, 587.0, 0.0, 180, 0.2).crush(5).at(200),
    ];
    const CONFIRM: [Voice; 2] = [Voice::tone(Wave::Square, 660.0, 0.0, 50, 0.2).crush(5), Voice::tone(Wave::Square, 990.0, 0.0, 90, 0.2).crush(5).at(50)];
    const SNOOZE: [Voice; 1] = [Voice::tone(Wave::Square, 700.0, 350.0, 110, 0.18).crush(5)];
    match ev {
        SoundEvent::Incident => &INCIDENT,
        SoundEvent::Confirm => &CONFIRM,
        SoundEvent::Snooze => &SNOOZE,
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Page => &PAGE,
        SoundEvent::Error => &ERR,
        SoundEvent::Unlock => &UNLOCK,
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: true,
    transition_frame: trans::frame,
    numeral: dots::numeral,
    meter: dots::meter,
    ring: dots::ring,
    spark: dots::spark,
    control: decor::control,
    controls: ControlStyle { row_h: 32, button_h: 32, chip_h: 22, press_dy: 1 },
    decor: decor::decor,
    widget: WidgetStyle { radius: Some(2), value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: Some(2), look_rings: true },
    flyout_size: panes::FLY_SIZE,
    flyout_layout: panes::fly_layout,
    item: panes::item,
    flyout: panes::flyout,
    unlock: panes::unlock,
    coin_fx: CoinFx::new(FxKind::Lime, 0.45, 0xC6F24E, 2.4),
    // 'lime' icon preset: 1 px strokes, LED cells with scan lines, near-square.
    icons: Some(IconPreset { stroke: 0.8, steps: true, corner: 0.1, glow: 0.0, ghost: false, brackets: false, scan: true }),
    sounds,
    ..Kit::family(tokens, (Transition::LimeUp, 0.480))
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pagetrans::Frame;

    #[test]
    fn flyout_layout_fits_every_scale() {
        for sc in [1.0f32, 1.25, 1.5, 1.75, 2.0] {
            let (w, h) = ((panes::FLY_SIZE.0 as f32 * sc).round() as i32, (panes::FLY_SIZE.1 as f32 * sc).round() as i32);
            let l = crate::flyout::plain_layout(w, h, sc);
            let l = panes::fly_layout(l, sc);
            let inside = |r: Rect| r.l >= 0 && r.t >= 0 && r.r <= w && r.b <= h && !r.is_empty();
            for r in [l.close, l.head, l.spark, l.avatar, l.culprit, l.times, l.open, l.snooze, l.end, l.timer] {
                assert!(inside(r), "{sc}: {r:?}");
            }
            // Buttons side by side, never overlapping; everything reads top to bottom.
            assert!(l.open.r <= l.snooze.l && l.snooze.r <= l.end.l, "{sc}");
            assert!(l.close.b <= (30.0 * sc).round() as i32, "{sc}: close inside the title bar");
            assert!(l.head.b <= l.spark.t && l.spark.b < l.avatar.t && l.avatar.b < l.open.t, "{sc}");
            // The countdown line (9 + 16 epx under the buttons) stays above the timer.
            assert!(l.end.b + (25.0 * sc).round() as i32 <= l.timer.t, "{sc}");
            // Hit testing finds each command.
            for b in [crate::flyout::Btn::Open, crate::flyout::Btn::Snooze, crate::flyout::Btn::End, crate::flyout::Btn::Close] {
                let r = l.rect(b);
                assert_eq!(l.hit((r.l + r.r) / 2, (r.t + r.b) / 2), Some(b), "{sc}");
            }
        }
    }

    #[test]
    fn tokens_are_the_prototype_palette() {
        let d = tokens(true);
        assert_eq!((d.bg, d.accent, d.fg), (hx(0x101112), hx(0xC6F24E), hx(0xE3ECD0)));
        assert_eq!(d.r_ctl, 0);
        assert_eq!(tokens(false).accent_fill, hx(0xC6F24E));
    }

    #[test]
    fn dissolve_starts_on_the_old_page_and_ends_on_the_new() {
        let tk = tokens(true);
        let (w, h) = (96usize, 60usize);
        let old = vec![0xFF11_2233u32; w * h];
        let new = vec![0xFF44_5566u32; w * h];
        let run = |t: f32| {
            let mut buf = vec![0u32; w * h];
            let mut f = Frame { buf: &mut buf, stride: w, region: Rect { l: 0, t: 0, r: w as i32, b: h as i32 }, w, h, old: &old, new: &new, t, dir: 1, scale: 1.0, panels: &[] };
            assert!(trans::frame(&mut f, &tk));
            buf
        };
        let end = run(1.0);
        assert!(end.iter().all(|&p| p == 0xFF44_5566), "t = 1 is the new page");
        // The wave, mid-way, mixes both pages and the dither colours.
        let mid = run(0.5);
        assert!(mid.iter().any(|&p| p != 0xFF11_2233 && p != 0xFF44_5566));
        // Mirrored runs do not panic and also end on the new page.
        let mut buf = vec![0u32; w * h];
        let mut f = Frame { buf: &mut buf, stride: w, region: Rect { l: 0, t: 0, r: w as i32, b: h as i32 }, w, h, old: &old, new: &new, t: 1.0, dir: -1, scale: 2.0, panels: &[] };
        assert!(trans::frame(&mut f, &tk));
        assert!(buf.iter().all(|&p| p == 0xFF44_5566));
    }

    #[test]
    fn every_event_has_a_terminal_voice() {
        for ev in [SoundEvent::Click, SoundEvent::Toggle(true), SoundEvent::Page, SoundEvent::Incident, SoundEvent::Confirm, SoundEvent::Snooze, SoundEvent::Unlock] {
            assert!(sounds(ev).iter().all(|v| v.wave == Wave::Square), "{ev:?}");
        }
    }
}
