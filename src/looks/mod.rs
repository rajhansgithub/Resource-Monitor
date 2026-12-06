//! The five looks added in 2.32 (Lime Terminal Upgraded, Tactile Hardware Upgraded, Warm Bento
//! Upgraded, Signal HUD, Flash Protocol) and the hook API every shared surface calls.
//!
//! One file per look (`lime_up.rs` ... `flash.rs`). Each holds that look's tokens (light + dark),
//! faces and a `KIT`: its answer to every hook below. A hook that is not filled in (the defaults in
//! this file) makes the caller draw the look's FAMILY the old way (`Look::family`: Lime Up, HUD and
//! Flash draw like Lime Terminal; Tactile Up like Tactile; Bento Up like Bento), so the app runs
//! with all eight looks from the start and a look builder fills in one hook at a time.
//!
//! The original three looks never reach a hook: every dispatch function here returns "not handled"
//! for them at once, and the caller takes the code path it always had (guarded by the tests in
//! `look.rs`: tokens byte-identical, text colours never fixed ink).
//!
//! HOOKS (what each look builder fills in, and where the shared code calls it):
//!
//! | hook (`Kit` field)    | called from                                   | default                         |
//! |-----------------------|-----------------------------------------------|---------------------------------|
//! | `tokens`, `faces`     | `look::tokens_for` / `faces_for`              | family tokens (placeholder)     |
//! | `caps`                | `look::label`                                 | capitals unless Bento family    |
//! | `numeral`             | `Canvas::numeral` (every big number)          | family LED / LCD / plain        |
//! | `meter`               | `Canvas::meter` (every level bar)             | family dots / ladder / pill     |
//! | `ring`                | `Canvas::ring` (rings, gauges)                | family ring                     |
//! | `spark`               | `Canvas::spark_dir` (charts, sparklines)      | family chart                    |
//! | `control`             | settings buttons / fields / chips / rows      | the old fills                   |
//! | `item`                | Insights item cards (`insights::view`)        | the old card                    |
//! | `decor`               | window, cards, widget, popup, flyout          | nothing                         |
//! | `transition*`         | `pagetrans` (main window page change)         | family transition               |
//! | `widget`, `popup`     | `overlay` / `popup` (style knobs)             | family values                   |
//! | `flyout_layout`       | `flyout` (where buttons / chart / texts go)   | `flyout::layout`                |
//! | `flyout`, `unlock`    | `flyout` (incident card), `achievements::ui`  | plain correct card              |
//! | `coin_fx`             | the D3D11 medal pass (`achievements::gpu`)    | `CoinFx::NONE`                  |
//! | `icons`               | `liticon` / `liquid`                          | `None` = the old drawing        |
//! | `sounds`              | `sounds` (UI sounds, off by default)          | a soft default palette          |
// The hook API is read by the five look files as they are filled in; until then parts of it are unused.
#![allow(dead_code)]

use crate::flyout::{FlyView, Layout, UnlockView};
use crate::look::{Faces, Look, Tokens, Transition};
use crate::pagetrans::Frame;
use crate::render::{Canvas, Rgba};
use crate::util::Rect;
use windows_sys::Win32::Graphics::Gdi::HFONT;

pub mod bento_up;
pub mod classic;
pub mod flash;
pub mod hud;
pub mod lime_up;
pub mod tactile_up;

// ------------------------------------------------------------------ hook data

/// What the coin's finish pass does (`coin-kit.js` fx names; `Crt` is Flash's).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FxKind {
    None,
    Crt,
    Lime,
    Hud,
    Bento,
    Tactile,
}

impl FxKind {
    /// The number the pixel shader switches on.
    pub fn code(self) -> u32 {
        self as u32
    }
}

/// Post-process of the real 3D coin (`achievements::gpu`). `None` is the exact old picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoinFx {
    pub kind: FxKind,
    /// 0..1 mix of the finished picture into the plain coin ("moderate": 0.4 to 0.5).
    pub amount: f32,
    /// Ink of the effect, 0..1 RGB.
    pub hue: [f32; 3],
    /// Cell size of the dot / dither grids in design pixels (a 104 px coin; it scales with the coin).
    pub cell: f32,
}

impl Default for CoinFx {
    fn default() -> CoinFx {
        CoinFx::NONE
    }
}

impl CoinFx {
    pub const NONE: CoinFx = CoinFx { kind: FxKind::None, amount: 0.0, hue: [1.0; 3], cell: 1.0 };

    pub const fn new(kind: FxKind, amount: f32, rgb: u32, cell: f32) -> CoinFx {
        CoinFx { kind, amount, hue: [((rgb >> 16) & 255) as f32 / 255.0, ((rgb >> 8) & 255) as f32 / 255.0, (rgb & 255) as f32 / 255.0], cell }
    }

    /// True when the pass would change nothing (the tile is not even copied).
    pub fn is_none(&self) -> bool {
        self.kind == FxKind::None || self.amount <= 0.0
    }
}

/// One look's icon theme (`icon-kit.js` presets). `Look::icon_preset` is `None` for the old three.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IconPreset {
    /// Multiplier of the outline width (1.0 = the look's family).
    pub stroke: f32,
    /// Square caps / pixel-stepped cells instead of soft ones.
    pub steps: bool,
    /// Corner radius factor of cells (0 square .. 1 pill).
    pub corner: f32,
    /// Halo around lit cells, px at 100 %.
    pub glow: f32,
    /// Outlined empty cells instead of a filled track.
    pub ghost: bool,
    /// Corner ticks around the glyph (HUD).
    pub brackets: bool,
    /// LED scan lines over lit cells (Lime).
    pub scan: bool,
}

impl IconPreset {
    pub const FAMILY: IconPreset = IconPreset { stroke: 1.0, steps: false, corner: 0.5, glow: 0.0, ghost: false, brackets: false, scan: false };
}

/// What kind of control surface `Kit::control` is asked to draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    /// A push button (accent = the primary one).
    Button { accent: bool },
    /// A text field, dropdown or stepper body.
    Field,
    /// A chip / pill (tone chips, filters, counts).
    Chip,
    /// A list row (solid ground, at least 32 epx tall).
    Row,
    /// A card / panel ground.
    Card,
    /// A switch track (`selected` = on); the rect is its track, the caller draws the On / Off word.
    Toggle { on: bool },
    /// A navigation pane item (`selected` = the page shown, `fill` = the selected row's ground the
    /// caller would use); drawn only for the selected, hovered or pressed row. The caller draws the
    /// icon and label, in `Kit::nav_ink` when the row is selected and the look gave one.
    Nav,
    /// A slider: the rect is the whole control, `a..b` the x range of the thumb's centre, `pm` the
    /// value in 1/1000 (the caller draws nothing else).
    Fader { pm: i32, a: i32, b: i32, dragging: bool },
}

/// Everything a look needs to paint the SURFACE of a control. The label is drawn by the caller.
pub struct ControlPaint<'a> {
    pub kind: ControlKind,
    pub rect: Rect,
    /// Corner radius in px as the caller would have used it.
    pub radius: f32,
    /// The fill the caller would have used (state already folded in).
    pub fill: Rgba,
    pub border: Rgba,
    pub hover: bool,
    pub pressed: bool,
    pub focus: bool,
    pub selected: bool,
    pub enabled: bool,
    /// dpi / 96.
    pub scale: f32,
    pub tk: &'a Tokens,
}

/// Row / chip / button measures of a look (epx), read where the layout is made.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlStyle {
    /// Minimum height of a list row (solid ground), epx.
    pub row_h: i32,
    pub button_h: i32,
    pub chip_h: i32,
    /// A pressed control moves by this much (px at 100 %), e.g. a keycap.
    pub press_dy: i32,
}

/// The taskbar widget: text / meters / both, values >= 12 px, labels >= 9 px, plain glyphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WidgetStyle {
    /// Corner radius override (epx); `None` = the tokens' `r_widget`.
    pub radius: Option<i32>,
    /// Smallest value / label size the widget may shrink to (px).
    pub value_px: i32,
    pub label_px: i32,
    /// Unlit "8" ghosts behind numerals (Lime / Tactile family) on or off.
    pub ghosts: bool,
}

/// The tray popup.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupStyle {
    /// Corner radius of its cards (epx); `None` = the old 10.
    pub radius: Option<i32>,
    /// Rings drawn as the look's own rings (`Kit::ring`) rather than the dial.
    pub look_rings: bool,
}

/// Where a `decor` call is drawing. Decor is the look's signature in NON-TEXT zones (reticle
/// brackets, screws, scan sweep, terminal rules, giant echo numerals...): it never draws under
/// text a reader needs, and it is called before the controls and text of its zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    /// The page area of the main window (behind everything), one per page.
    Page(crate::nav::Page),
    /// The navigation pane.
    Nav,
    /// A card / panel (Overview, Monitor, Insights, Settings).
    Card,
    /// The taskbar widget's ground.
    Widget,
    /// The tray popup's ground.
    Popup,
    /// The incident flyout and unlock toast ground.
    Flyout,
}

pub struct DecorCtx<'a> {
    pub zone: Zone,
    pub rect: Rect,
    pub tk: &'a Tokens,
    /// dpi / 96.
    pub scale: f32,
    /// Seconds since start, for slow ambient motion (callers pass 0.0 for still frames).
    pub t: f32,
    /// Reduced motion: no ambient motion.
    pub reduced: bool,
}

/// An Insights item card (an incident, a sleep event...) about to be drawn (`Kit::item`).
pub struct ItemPaint<'a> {
    pub rect: Rect,
    /// Corner radius in px as the caller would have used it.
    pub radius: f32,
    /// The tone colour of the item (as a graphic) and which tone it is.
    pub tone: Rgba,
    pub kind: crate::insights::Tone,
    /// The text inks the caller would use on the plain card.
    pub fg: Rgba,
    pub dim: Rgba,
    /// dpi / 96.
    pub scale: f32,
    pub tk: &'a Tokens,
}

/// A chip, a segmented control's track or one of its segments about to be drawn (`chip`).
pub struct ChipPaint<'a> {
    pub rect: Rect,
    /// The active segment / chip (the look floods it with its accent) or the plain one (track, idle chip).
    pub selected: bool,
    pub hover: bool,
    /// dpi / 96.
    pub scale: f32,
    pub tk: &'a Tokens,
}

/// Ring / gauge request (`Canvas::ring`).
#[derive(Clone, Copy, Debug)]
pub struct RingSpec {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub thick: f32,
    pub frac: f32,
    pub c: Rgba,
}

/// Events a look can voice (UI sounds, off by default).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundEvent {
    Click,
    Toggle(bool),
    Page,
    Confirm,
    Error,
    Incident,
    Unlock,
    Snooze,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wave {
    Sine,
    Square,
    Saw,
    Tri,
    Noise,
}

/// One synthesized voice; a sound is a few of them layered (`sounds::render`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Voice {
    pub wave: Wave,
    /// Start frequency Hz; `f2` = end frequency (exponential glide; 0 = none).
    pub f1: f32,
    pub f2: f32,
    /// Start (ms after the sound begins) and length (ms).
    pub at_ms: u32,
    pub dur_ms: u32,
    /// 0..1.
    pub gain: f32,
    /// Fade-in ms (a click needs about 1).
    pub attack_ms: u32,
    /// FM: modulator = carrier x ratio, index in carrier-frequency units (0 = off).
    pub fm_ratio: f32,
    pub fm_idx: f32,
    /// Bit depth to crush to (0 = clean), e.g. 4 for an 8-bit blip.
    pub bits: u8,
    /// One-pole low-pass cut-off Hz (0 = off), for soft pops.
    pub lp_hz: f32,
}

impl Voice {
    pub const fn tone(wave: Wave, f1: f32, f2: f32, dur_ms: u32, gain: f32) -> Voice {
        Voice { wave, f1, f2, at_ms: 0, dur_ms, gain, attack_ms: 2, fm_ratio: 0.0, fm_idx: 0.0, bits: 0, lp_hz: 0.0 }
    }
    pub const fn at(mut self, ms: u32) -> Voice {
        self.at_ms = ms;
        self
    }
    pub const fn crush(mut self, bits: u8) -> Voice {
        self.bits = bits;
        self
    }
    pub const fn lowpass(mut self, hz: f32) -> Voice {
        self.lp_hz = hz;
        self
    }
    pub const fn fm(mut self, ratio: f32, idx: f32) -> Voice {
        self.fm_ratio = ratio;
        self.fm_idx = idx;
        self
    }
}

// ------------------------------------------------------------------ the kit

/// A look's answers to every hook. Fill the fields of your look's `KIT` (in its file) one by one;
/// the rest stays at `Kit::FAMILY`.
pub struct Kit {
    pub tokens: fn(dark: bool) -> Tokens,
    /// `fn(family_faces, bundled_fonts_ok)`.
    pub faces: fn(Faces, bool) -> Faces,
    pub caps: bool,
    pub transition: (Transition, f32),
    /// Draw one frame of the page transition into `Frame::buf`; false = play the family's.
    pub transition_frame: fn(&mut Frame, &Tokens) -> bool,
    /// Vertical offset (px) of the incoming page, `fn(t, scale)`; `None` = the family's.
    pub transition_dy: fn(f32, f32) -> Option<i32>,
    /// Draw a big number; `Some(width)` when drawn.
    pub numeral: fn(&mut Canvas, HFONT, &str, i32, i32, Rgba) -> Option<i32>,
    /// Draw a level bar `(rect, frac, lit, track)`; false = the family's.
    pub meter: fn(&mut Canvas, Rect, f32, Rgba, Rgba) -> bool,
    pub ring: fn(&mut Canvas, RingSpec) -> bool,
    /// Draw a chart `(rect, data 0..1 oldest first, colour, hang from the top)`.
    pub spark: fn(&mut Canvas, Rect, &[f32], Rgba, bool) -> bool,
    /// Draw a control surface (not its label); false = the caller's old fill.
    pub control: fn(&mut Canvas, &ControlPaint) -> bool,
    /// Paint the whole surface of an Insights item card (ground, border, tone marker); `Some((ink,
    /// dim))` = painted, with the colours of the text on it; `None` = the caller draws the plain card.
    pub item: fn(&mut Canvas, &ItemPaint) -> Option<(Rgba, Rgba)>,
    pub controls: ControlStyle,
    pub decor: fn(&mut Canvas, &DecorCtx),
    pub widget: WidgetStyle,
    pub popup: PopupStyle,
    /// Size of the incident flyout in epx (w, h).
    pub flyout_size: (i32, i32),
    /// Where the flyout's buttons, chart and texts go for a `w` x `h` px window at `scale`; `None` =
    /// the plain layout of `flyout::layout`. Hit testing uses it, so a painter draws into it.
    pub flyout_layout: fn(i32, i32, f32) -> Option<Layout>,
    /// Paint the incident flyout (card, text, spark, buttons, timer) into the layout of `FlyView`.
    pub flyout: fn(&mut Canvas, &FlyView) -> bool,
    /// Paint the unlock toast's card and text around the coin's rect.
    pub unlock: fn(&mut Canvas, &UnlockView) -> bool,
    pub coin_fx: CoinFx,
    pub icons: Option<IconPreset>,
    pub sounds: fn(SoundEvent) -> &'static [Voice],
    /// Ink of the icon and label of the selected nav row drawn by `ControlKind::Nav`; `None` = the family's.
    pub nav_ink: fn(&Tokens) -> Option<Rgba>,
    /// False when the page decor is fixed to the window (not to the page content), so a scroll must
    /// redraw the page instead of moving its pixels (`settings_ui::can_shift`).
    pub scroll_shift: bool,
}

fn no_frame(_: &mut Frame, _: &Tokens) -> bool {
    false
}
fn no_dy(_: f32, _: f32) -> Option<i32> {
    None
}
fn no_numeral(_: &mut Canvas, _: HFONT, _: &str, _: i32, _: i32, _: Rgba) -> Option<i32> {
    None
}
fn no_meter(_: &mut Canvas, _: Rect, _: f32, _: Rgba, _: Rgba) -> bool {
    false
}
fn no_ring(_: &mut Canvas, _: RingSpec) -> bool {
    false
}
fn no_spark(_: &mut Canvas, _: Rect, _: &[f32], _: Rgba, _: bool) -> bool {
    false
}
fn no_control(_: &mut Canvas, _: &ControlPaint) -> bool {
    false
}
fn no_item(_: &mut Canvas, _: &ItemPaint) -> Option<(Rgba, Rgba)> {
    None
}
fn no_decor(_: &mut Canvas, _: &DecorCtx) {}
fn no_ink(_: &Tokens) -> Option<Rgba> {
    None
}
fn keep_faces(f: Faces, _: bool) -> Faces {
    f
}
fn no_layout(_: i32, _: i32, _: f32) -> Option<Layout> {
    None
}
fn no_fly(_: &mut Canvas, _: &FlyView) -> bool {
    false
}
fn no_unlock(_: &mut Canvas, _: &UnlockView) -> bool {
    false
}

/// A soft default sound palette: a quiet tick and a two-note chime for the big moments.
pub fn default_sounds(ev: SoundEvent) -> &'static [Voice] {
    const CLICK: [Voice; 1] = [Voice::tone(Wave::Sine, 1400.0, 900.0, 22, 0.35)];
    const ON: [Voice; 1] = [Voice::tone(Wave::Sine, 700.0, 1100.0, 40, 0.35)];
    const OFF: [Voice; 1] = [Voice::tone(Wave::Sine, 1000.0, 600.0, 40, 0.35)];
    const PAGE: [Voice; 1] = [Voice::tone(Wave::Tri, 520.0, 780.0, 70, 0.25).lowpass(3000.0)];
    const OK: [Voice; 2] = [Voice::tone(Wave::Sine, 660.0, 0.0, 80, 0.3), Voice::tone(Wave::Sine, 990.0, 0.0, 140, 0.3).at(70)];
    const ERR: [Voice; 1] = [Voice::tone(Wave::Square, 220.0, 150.0, 140, 0.2).lowpass(1800.0)];
    const INC: [Voice; 2] = [Voice::tone(Wave::Sine, 880.0, 0.0, 110, 0.3), Voice::tone(Wave::Sine, 660.0, 0.0, 160, 0.3).at(120)];
    const WIN: [Voice; 3] = [
        Voice::tone(Wave::Sine, 523.0, 0.0, 110, 0.3),
        Voice::tone(Wave::Sine, 659.0, 0.0, 110, 0.3).at(90),
        Voice::tone(Wave::Sine, 784.0, 0.0, 260, 0.3).at(180),
    ];
    const SNZ: [Voice; 1] = [Voice::tone(Wave::Sine, 600.0, 420.0, 120, 0.25)];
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

impl Kit {
    /// Every hook at its "draw the family's" default. A look file builds its `KIT` from this with
    /// `..Kit::family(tokens, family)`.
    pub const fn family(tokens: fn(bool) -> Tokens, transition: (Transition, f32)) -> Kit {
        Kit {
            tokens,
            faces: keep_faces,
            caps: true,
            transition,
            transition_frame: no_frame,
            transition_dy: no_dy,
            numeral: no_numeral,
            meter: no_meter,
            ring: no_ring,
            spark: no_spark,
            control: no_control,
            controls: ControlStyle { row_h: 32, button_h: 32, chip_h: 22, press_dy: 0 },
            decor: no_decor,
            widget: WidgetStyle { radius: None, value_px: 12, label_px: 9, ghosts: true },
            popup: PopupStyle { radius: None, look_rings: false },
            flyout_size: (400, 188),
            flyout_layout: no_layout,
            item: no_item,
            flyout: no_fly,
            unlock: no_unlock,
            coin_fx: CoinFx::NONE,
            icons: None,
            sounds: default_sounds,
            nav_ink: no_ink,
            scroll_shift: true,
        }
    }
}

/// The kit of a 2.32 look; `None` for the original three (their code paths are the old ones).
pub fn kit(look: Look) -> Option<&'static Kit> {
    match look {
        Look::LimeUp => Some(&lime_up::KIT),
        Look::TactileUp => Some(&tactile_up::KIT),
        Look::BentoUp => Some(&bento_up::KIT),
        Look::Hud => Some(&hud::KIT),
        Look::Flash => Some(&flash::KIT),
        // Default: tokens, faces, transition and sounds of its own; every surface on the old paths.
        Look::Classic => Some(&classic::KIT),
        Look::Lime | Look::Tactile | Look::Bento => None,
    }
}

// ------------------------------------------------------------------ dispatch (called by shared code)

/// Tokens of any look (the original three come from `look.rs`).
pub fn tokens(look: Look, dark: bool) -> Tokens {
    match kit(look) {
        Some(k) => (k.tokens)(dark),
        None => crate::look::tokens_for(look, dark),
    }
}

/// Faces of a 2.32 look: its kit's, over the family's (which also serve when the bundled fonts failed).
pub fn faces(look: Look, family: Faces, bundled: bool) -> Faces {
    match kit(look) {
        Some(k) => (k.faces)(family, bundled && crate::fonts::ready_extra()),
        None => family,
    }
}

pub fn caps(look: Look) -> bool {
    match kit(look) {
        Some(k) => k.caps,
        None => look.family() != Look::Bento,
    }
}

pub fn transition(look: Look) -> (Transition, f32) {
    match kit(look) {
        Some(k) => k.transition,
        None => look.transition(),
    }
}

/// Draw one transition frame for `look`'s own transition; false = the caller plays the family's.
pub fn transition_frame(look: Look, f: &mut Frame, tk: &Tokens) -> bool {
    kit(look).is_some_and(|k| (k.transition_frame)(f, tk))
}

pub fn transition_dy(look: Look, t: f32, scale: f32) -> Option<i32> {
    kit(look).and_then(|k| (k.transition_dy)(t, scale))
}

pub fn numeral(cv: &mut Canvas, look: Look, font: HFONT, s: &str, x: i32, y: i32, c: Rgba) -> Option<i32> {
    kit(look).and_then(|k| (k.numeral)(cv, font, s, x, y, c))
}

pub fn meter(cv: &mut Canvas, look: Look, r: Rect, frac: f32, c: Rgba, track: Rgba) -> bool {
    kit(look).is_some_and(|k| (k.meter)(cv, r, frac, c, track))
}

pub fn ring(cv: &mut Canvas, look: Look, spec: RingSpec) -> bool {
    kit(look).is_some_and(|k| (k.ring)(cv, spec))
}

pub fn spark(cv: &mut Canvas, look: Look, r: Rect, data: &[f32], c: Rgba, down: bool) -> bool {
    kit(look).is_some_and(|k| (k.spark)(cv, r, data, c, down))
}

pub fn control(cv: &mut Canvas, look: Look, p: &ControlPaint) -> bool {
    kit(look).is_some_and(|k| (k.control)(cv, p))
}

/// The look's own ground for an Insights item card: the ink and dim ink of its text, or `None`.
pub fn item(cv: &mut Canvas, look: Look, p: &ItemPaint) -> Option<(Rgba, Rgba)> {
    kit(look).and_then(|k| (k.item)(cv, p))
}

/// A chip (or segmented control track / segment) in `look`'s own style, through `ControlKind::Chip`.
/// Returns the ink for a label on it (`on_accent` on a selected one), or `None` when the look leaves
/// the chip to the caller (the original three looks, or a hook that declined).
pub fn chip(cv: &mut Canvas, look: Look, p: &ChipPaint) -> Option<Rgba> {
    let tk = p.tk;
    let cp = ControlPaint {
        kind: ControlKind::Chip,
        rect: p.rect,
        radius: p.rect.h() as f32 / 2.0,
        fill: if p.selected { tk.accent_fill } else { tk.raised },
        border: tk.border2,
        hover: p.hover,
        pressed: false,
        focus: false,
        selected: p.selected,
        enabled: true,
        scale: p.scale,
        tk,
    };
    control(cv, look, &cp).then(|| if p.selected { tk.on_accent } else { tk.fg })
}

/// The ink of the selected nav row's icon and label in `look`'s own nav (`None` = the family's ink).
pub fn nav_ink(look: Look, tk: &Tokens) -> Option<Rgba> {
    kit(look).and_then(|k| (k.nav_ink)(tk))
}

pub fn control_style(look: Look) -> ControlStyle {
    kit(look).map_or(ControlStyle { row_h: 32, button_h: 32, chip_h: 22, press_dy: 0 }, |k| k.controls)
}

pub fn decor(cv: &mut Canvas, look: Look, ctx: &DecorCtx) {
    if let Some(k) = kit(look) {
        (k.decor)(cv, ctx);
    }
}

pub fn widget_style(look: Look) -> WidgetStyle {
    kit(look).map_or(WidgetStyle { radius: None, value_px: 12, label_px: 9, ghosts: true }, |k| k.widget)
}

pub fn popup_style(look: Look) -> PopupStyle {
    kit(look).map_or(PopupStyle { radius: None, look_rings: false }, |k| k.popup)
}

pub fn flyout_size(look: Look) -> (i32, i32) {
    kit(look).map_or((400, 188), |k| k.flyout_size)
}

/// The look's own flyout layout (`None` = `flyout::layout`).
pub fn flyout_layout(look: Look, w: i32, h: i32, scale: f32) -> Option<Layout> {
    kit(look).and_then(|k| (k.flyout_layout)(w, h, scale))
}

/// The look's own flyout painter; false = the plain default in `flyout`.
pub fn paint_flyout(cv: &mut Canvas, look: Look, v: &FlyView) -> bool {
    kit(look).is_some_and(|k| (k.flyout)(cv, v))
}

pub fn paint_unlock(cv: &mut Canvas, look: Look, v: &UnlockView) -> bool {
    kit(look).is_some_and(|k| (k.unlock)(cv, v))
}

/// The coin's finish pass for `look` (`CoinFx::NONE` for the original three).
pub fn coin_fx(look: Look) -> CoinFx {
    let mut fx = kit(look).map_or(CoinFx::NONE, |k| k.coin_fx);
    if look == Look::Flash && !fx.is_none() {
        // Flash floods every page in its own hue: the coin's CRT print follows the page last drawn.
        let h = flash::last_hue().h;
        fx.hue = [h.0 as f32 / 255.0, h.1 as f32 / 255.0, h.2 as f32 / 255.0];
    }
    fx
}

pub fn icon_preset(look: Look) -> Option<IconPreset> {
    kit(look).and_then(|k| k.icons)
}

/// True when a scroll of the page may move its pixels (the old looks and every look whose decor scrolls with it).
pub fn scroll_shift(look: Look) -> bool {
    kit(look).is_none_or(|k| k.scroll_shift)
}

/// Held while the main window draws one frame of a page: a look whose accent follows the view (Flash's
/// flooding hue) sets it for that page and puts it back on drop. Inert for every other look.
pub struct ViewScope(bool);

impl Drop for ViewScope {
    fn drop(&mut self) {
        if self.0 {
            flash::leave_view();
        }
    }
}

pub fn view_scope(look: Look, page: crate::nav::Page, dev: Option<crate::sensors::deep::Dev>) -> ViewScope {
    if look == Look::Flash {
        flash::enter_view(page, dev);
        return ViewScope(true);
    }
    ViewScope(false)
}

pub fn sounds(look: Look, ev: SoundEvent) -> &'static [Voice] {
    match kit(look) {
        Some(k) => (k.sounds)(ev),
        None => default_sounds(ev),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_looks_have_no_kit_and_new_ones_do() {
        for l in Look::ALL {
            assert_eq!(kit(l).is_some(), l.is_new() || l == Look::Classic, "{l:?}");
        }
    }

    #[test]
    fn new_looks_start_from_their_family() {
        // The placeholders keep the app running with all eight looks: the kit's transition plays
        // the family's until the look draws its own.
        for l in Look::ALL.into_iter().filter(|l| l.is_new()) {
            let (tr, d) = l.transition();
            assert_eq!(tr.base(), l.family().transition().0, "{l:?}");
            assert!(d > 0.1 && d < 1.5);
            assert_eq!(l.bt_layout(), l.family().bt_layout(), "{l:?}");
        }
    }

    #[test]
    fn coin_fx_is_none_for_the_old_looks() {
        for l in [Look::Lime, Look::Tactile, Look::Bento] {
            assert!(coin_fx(l).is_none());
            assert_eq!(icon_preset(l), None);
        }
        for l in Look::ALL.into_iter().filter(|l| l.is_new()) {
            let fx = coin_fx(l);
            assert!(fx.kind != FxKind::None && fx.amount > 0.2 && fx.amount <= 0.6, "{l:?}: a moderate fx");
        }
    }

    #[test]
    fn every_look_voices_every_event() {
        use SoundEvent::*;
        for l in Look::ALL {
            for ev in [Click, Toggle(true), Toggle(false), Page, Confirm, Error, Incident, Unlock, Snooze] {
                let v = sounds(l, ev);
                assert!(!v.is_empty(), "{l:?} {ev:?}");
                for x in v {
                    assert!(x.dur_ms > 0 && x.dur_ms <= 600 && x.gain > 0.0 && x.gain <= 1.0, "{l:?} {ev:?}");
                }
            }
        }
    }
}
