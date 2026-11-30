//! Warm Bento Upgraded (`bento_up`). Prototype: design-lab/03-warm-bento (v4).
//!
//! Squishy tiles on a warm greige ground: Bricolage Grotesque display numbers, Figtree body, white
//! and black compartments, yellow accent (ochre where yellow would be text), springy pop on press.
//!
//! What is different from Warm Bento (its family):
//!   tokens / faces   : the prototype palette, light + dark; Figtree for labels too
//!   numeral          : hero numbers get a soft cushion under them
//!   meter / ring     : liquid pills in an inset compartment, rings with a glossy lip
//!   spark            : liquid chart (smooth surface, deep colour below, lit crest, a bead at "now")
//!   control / decor  : squishy pills (spring squash), cushions on every card: lit lip, inner shade,
//!                      soft drop shadow, warm glow and two blobs behind each page
//!   transition       : two tone splash (orange rim, yellow body) and a spring settle of the new page
//!   widget / popup   : bevelled widget pill, 24 px popup cards
//!   flyout / unlock  : the dark squishy tile (chips, liquid chart, pills, filling compartment timer)
//!   icons / sounds   : `bento` icon preset (thick soft strokes); soft sine pops, a marimba win

mod fly;
pub(crate) mod paint;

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
    // Body and labels in Figtree, headlines and big numbers in Bricolage Grotesque (display optical size).
    Faces { ui: FIG, display: BRIC, num: BRIC, lcd: BRIC, mono: FIG, title_weight: 700, num_weight: 700 }
}

/// Hero numbers sit on a soft cushion: the same digits, one pixel low, in a faint copy of their ink.
/// Anything that is not a hero number (taskbar widget, list values) stays plain.
fn numeral(cv: &mut Canvas, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    let h = cv.measure(font, "0").1;
    if h < 30 {
        return None;
    }
    let halo = cv.halo.take();
    cv.text(font, s, x, y + (h / 28).max(1), c.with_a((c.3 as u32 * 36 / 255) as u8));
    cv.halo = halo;
    Some(cv.text(font, s, x, y, c))
}

// ------------------------------------------------------------------ transition

/// The splash of the dock (`ph` in the prototype): an orange blob with a yellow one inside it.
const IN: f32 = 0.38;
const OUT: f32 = 0.50;
const ORANGE: Rgba = Rgba(255, 122, 47, 255);

fn clamp01(x: f32) -> f32 {
    x.clamp(0.0, 1.0)
}

fn span(t: f32, a: f32, b: f32) -> f32 {
    clamp01((t - a) / (b - a).max(1e-4))
}

fn k256(f: f32) -> u32 {
    (clamp01(f) * 256.0).round() as u32
}

#[derive(Clone, Copy)]
enum Src {
    Solid(u32),
    Old,
    New,
}

fn transition_frame(f: &mut Frame, tk: &Tokens) -> bool {
    use crate::pagetrans::{lerp, premul};
    let (w, h) = (f.w, f.h);
    if w == 0 || h == 0 {
        return true;
    }
    let yel = premul(tk.accent_fill);
    let org = premul(ORANGE);
    let bow = (w as f32 * 0.26).min(120.0 * f.scale);
    let rim = (22.0 * f.scale).min(w as f32 * 0.07).max(4.0);
    let travel = w as f32 + 2.0 * bow + rim;
    let out = f.t >= OUT;
    // In: a soft landing (fast start); out: ease in-out, so the page lifts off with a little weight.
    let edge_t = if out {
        let x = span(f.t, OUT, 1.0);
        if x < 0.5 {
            4.0 * x * x * x
        } else {
            1.0 - (-2.0 * x + 2.0).powi(3) / 2.0
        }
    } else {
        1.0 - (1.0 - span(f.t, 0.0, IN)).powi(4)
    };
    // Sources before the first edge, between the edges, after the second.
    let (sa, sb, sc) = if out { (Src::New, Src::Solid(org), Src::Solid(yel)) } else { (Src::Solid(yel), Src::Solid(org), Src::Old) };
    let hh = h as f32 / 2.0;
    let fwd = f.dir >= 0;
    let (old, new) = (f.old, f.new);
    let px = |s: Src, y: usize, x: usize| -> u32 {
        match s {
            Src::Solid(c) => c,
            Src::Old => old[y * w + x],
            Src::New => new[y * w + x],
        }
    };
    for y in 0..h {
        let v = (y as f32 + 0.5 - hh) / hh.max(1.0);
        let e = -2.0 * bow - if out { rim } else { 0.0 } + travel * edge_t + bow * (1.0 - v * v);
        let (b1, b2) = if out { (e, e + rim) } else { (e - rim, e) };
        let o = (f.region.t as usize + y) * f.stride + f.region.l as usize;
        let row = &mut f.buf[o..o + w];
        let i0 = (b1.floor().max(0.0) as usize).min(w);
        let i1 = ((b2.floor().max(0.0) as usize) + 1).min(w);
        // Pure spans on both sides of the band that holds the two edges.
        let mut put = |from: usize, to: usize, s: Src| {
            for fx in from..to {
                let x = if fwd { fx } else { w - 1 - fx };
                row[x] = px(s, y, x);
            }
        };
        if fwd {
            match sa {
                Src::Solid(c) => row[..i0].fill(c),
                Src::New => row[..i0].copy_from_slice(&new[y * w..y * w + i0]),
                Src::Old => row[..i0].copy_from_slice(&old[y * w..y * w + i0]),
            }
            match sc {
                Src::Solid(c) => row[i1..].fill(c),
                Src::New => row[i1..].copy_from_slice(&new[y * w + i1..y * w + w]),
                Src::Old => row[i1..].copy_from_slice(&old[y * w + i1..y * w + w]),
            }
        } else {
            put(0, i0, sa);
            put(i1, w, sc);
        }
        for fx in i0..i1 {
            let x = if fwd { fx } else { w - 1 - fx };
            let (c1, c2) = (clamp01(b1 - fx as f32), clamp01(b2 - fx as f32));
            let bc = lerp(px(sc, y, x), px(sb, y, x), k256(c2));
            row[x] = lerp(bc, px(sa, y, x), k256(c1));
        }
    }
    true
}

/// The new page lands with a spring: it starts a little low under the splash and settles with one small overshoot.
fn transition_dy(t: f32, scale: f32) -> Option<i32> {
    let p = span(t, OUT, 1.0);
    let x = if p <= 0.0 { 1.0 } else { (-5.2 * p).exp() * (9.0 * p).cos() };
    Some((14.0 * scale * x).round() as i32)
}

// ------------------------------------------------------------------ sounds

fn sounds(ev: SoundEvent) -> &'static [Voice] {
    // Soft sine pops, a little rubbery; the win is a marimba (sine with a short FM bell on the attack).
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Sine, 520.0, 320.0, 60, 0.4).lowpass(2400.0)];
    const ON: [Voice; 1] = [Voice::tone(Wave::Sine, 380.0, 760.0, 90, 0.4).lowpass(2600.0)];
    const OFF: [Voice; 1] = [Voice::tone(Wave::Sine, 600.0, 300.0, 90, 0.4).lowpass(2600.0)];
    const PAGE: [Voice; 2] = [Voice::tone(Wave::Sine, 300.0, 620.0, 110, 0.3).lowpass(2400.0), Voice::tone(Wave::Sine, 620.0, 480.0, 90, 0.18).at(60).lowpass(2400.0)];
    const OK: [Voice; 2] = [Voice::tone(Wave::Sine, 523.0, 0.0, 120, 0.3).lowpass(3000.0), Voice::tone(Wave::Sine, 784.0, 0.0, 200, 0.3).at(80).lowpass(3000.0)];
    const ERR: [Voice; 2] = [Voice::tone(Wave::Sine, 260.0, 150.0, 150, 0.4).lowpass(1200.0), Voice::tone(Wave::Sine, 200.0, 120.0, 180, 0.3).at(110).lowpass(1000.0)];
    const INC: [Voice; 3] = [
        Voice::tone(Wave::Sine, 740.0, 560.0, 120, 0.35).lowpass(2600.0),
        Voice::tone(Wave::Sine, 740.0, 560.0, 120, 0.35).at(150).lowpass(2600.0),
        Voice::tone(Wave::Sine, 440.0, 330.0, 200, 0.3).at(300).lowpass(2000.0),
    ];
    const SNZ: [Voice; 1] = [Voice::tone(Wave::Sine, 640.0, 360.0, 160, 0.3).lowpass(1800.0)];
    const UNLOCK: [Voice; 5] = [
        Voice::tone(Wave::Sine, 523.0, 0.0, 200, 0.3).fm(4.0, 0.5),
        Voice::tone(Wave::Sine, 659.0, 0.0, 200, 0.3).at(90).fm(4.0, 0.5),
        Voice::tone(Wave::Sine, 784.0, 0.0, 200, 0.3).at(180).fm(4.0, 0.5),
        Voice::tone(Wave::Sine, 1047.0, 0.0, 420, 0.3).at(270).fm(4.0, 0.5),
        Voice::tone(Wave::Sine, 523.0, 0.0, 420, 0.16).at(270),
    ];
    match ev {
        SoundEvent::Click => &CLICK,
        SoundEvent::Toggle(true) => &ON,
        SoundEvent::Toggle(false) => &OFF,
        SoundEvent::Page => &PAGE,
        SoundEvent::Confirm => &OK,
        SoundEvent::Error => &ERR,
        SoundEvent::Incident => &INC,
        SoundEvent::Snooze => &SNZ,
        SoundEvent::Unlock => &UNLOCK,
    }
}

pub static KIT: Kit = Kit {
    faces,
    caps: false,
    transition_frame,
    transition_dy,
    numeral,
    meter: paint::meter,
    ring: paint::ring,
    spark: paint::spark,
    control: paint::control,
    controls: ControlStyle { row_h: 36, button_h: 36, chip_h: 24, press_dy: 0 },
    decor: paint::decor,
    widget: WidgetStyle { radius: None, value_px: 12, label_px: 9, ghosts: false },
    popup: PopupStyle { radius: Some(24), look_rings: true },
    flyout_size: (404, 200),
    item: fly::item,
    flyout: fly::flyout,
    unlock: fly::unlock,
    coin_fx: CoinFx::new(FxKind::Bento, 0.40, 0xFFB36B, 1.0),
    icons: Some(IconPreset { stroke: 1.4, steps: false, corner: 1.0, glow: 0.0, ghost: false, brackets: false, scan: false }),
    sounds,
    ..Kit::family(tokens, (Transition::BentoUp, 0.46))
};
