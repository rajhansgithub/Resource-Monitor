//! Smooth scrolling shared by the main window and the tray hover window: wheel notches ease out
//! and quick ones build speed, touchpads are followed closely, and the thumb shows where you are.
//! Pure maths (no window), so it is tested here.

use std::time::Instant;
use windows_sys::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_GETWHEELSCROLLLINES};

/// Scroll smoothing (s): a notch eases out over ~0.2 s; touchpads follow closely.
pub const TAU: f32 = 0.065;
pub const TAU_PRECISE: f32 = 0.028;

/// One frame of the ease toward `target`: the new position, and whether it is still moving.
/// Exponential: quick start, soft landing, the same at 60 or 144 Hz.
pub fn ease(pos: f32, target: f32, tau: f32, dt: f32) -> (f32, bool) {
    let d = target - pos;
    if d.abs() < 0.5 {
        return (target, false);
    }
    let p = pos + d * (1.0 - (-dt / tau.max(0.005)).exp());
    if (target - p).abs() < 0.5 {
        (target, false)
    } else {
        (p, true)
    }
}

/// What a wheel message means: how fast to follow it and how much to boost it.
/// `last` remembers the notch before (time, direction, boost).
pub fn wheel(last: &mut Option<(Instant, i32, f32)>, delta: i32, now: Instant) -> (f32, f32) {
    // Precision touchpads send small deltas many times a second: follow them closely. A mouse
    // wheel sends whole notches (120): ease each one out, and quick notches in a row build speed.
    if delta % 120 != 0 {
        return (TAU_PRECISE, 1.0);
    }
    let dir = delta.signum();
    let mut boost = 1.0f32;
    if let Some((t, d, b)) = *last {
        if d == dir && (now - t).as_secs_f32() < 0.09 {
            boost = (b + 0.2).min(2.5);
        }
    }
    *last = Some((now, dir, boost));
    (TAU, boost)
}

/// Pixels per wheel notch: the user's "lines to scroll" (Mouse settings) times
/// a line, or a page when it is set to one screen at a time.
pub fn wheel_px(line: i32, page: i32) -> i32 {
    let mut lines: u32 = 3;
    // SAFETY: valid out pointer of the documented size.
    unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, &mut lines as *mut u32 as *mut core::ffi::c_void, 0) };
    if lines == u32::MAX {
        return (page * 7 / 8).max(line);
    }
    line * lines.clamp(1, 20) as i32
}

/// Scroll bar thumb in a track `track` px tall for `view` px of `content`: (top, height).
pub fn thumb(track: i32, view: i32, content: i32, pos: f32, min: i32) -> (i32, i32) {
    let h = ((track as i64 * view as i64 / content.max(1) as i64) as i32).max(min).min(track);
    let max = (content - view).max(1) as f32;
    (((track - h) as f32 * (pos / max).clamp(0.0, 1.0)).round() as i32, h)
}

/// A scrolling view: where it is, where it is going.
#[derive(Default)]
pub struct Scroll {
    /// Shown offset, px.
    pub pos: f32,
    /// Where it eases to, px.
    pub target: i32,
    /// Furthest offset (content minus view), px.
    pub max: i32,
    tau: f32,
    last: Option<(Instant, i32, f32)>,
    frame: Option<Instant>,
}

impl Scroll {
    pub fn px(&self) -> i32 {
        self.pos.round() as i32
    }

    /// Back to the top (the window opens).
    pub fn reset(&mut self) {
        *self = Scroll { max: self.max, ..Scroll::default() };
    }

    /// The content or the view changed size: never past the end.
    pub fn set_max(&mut self, max: i32) {
        self.max = max.max(0);
        self.target = self.target.clamp(0, self.max);
        self.pos = self.pos.clamp(0.0, self.max as f32);
    }

    /// Wheel turned: keep adding to where the scroll is heading, so fast notches add up.
    /// Returns whether there is anywhere to go.
    pub fn wheel(&mut self, delta: i32, step: i32, now: Instant) -> bool {
        let (tau, boost) = wheel(&mut self.last, delta, now);
        self.tau = tau;
        let px = (delta as f32 * step as f32 / 120.0 * boost).round() as i32;
        self.target = (self.target - px).clamp(0, self.max);
        self.moving()
    }

    pub fn jump(&mut self, to: i32) {
        self.target = to.clamp(0, self.max);
        self.pos = self.target as f32;
    }

    pub fn moving(&self) -> bool {
        (self.target as f32 - self.pos).abs() >= 0.5
    }

    /// Motion starts now (the first frame has no frame before it).
    pub fn begin(&mut self) {
        self.frame = None;
    }

    /// One animation frame; returns whether it still moves.
    pub fn tick(&mut self, now: Instant) -> bool {
        let dt = self.frame.map_or(1.0 / 60.0, |t| (now - t).as_secs_f32()).clamp(0.0, 0.1);
        self.frame = Some(now);
        let tau = if self.tau > 0.0 { self.tau } else { TAU };
        let (p, busy) = ease(self.pos, self.target as f32, tau, dt);
        self.pos = p;
        busy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn ease_lands_exactly_and_never_overshoots() {
        let mut p = 0.0f32;
        let mut frames = 0;
        loop {
            let (n, busy) = ease(p, 500.0, TAU, 1.0 / 60.0);
            assert!(n >= p && n <= 500.0);
            p = n;
            frames += 1;
            if !busy {
                break;
            }
        }
        assert_eq!(p, 500.0);
        assert!(frames > 4 && frames < 60, "{frames} frames");
    }

    #[test]
    fn wheel_stops_at_both_ends() {
        let mut s = Scroll::default();
        s.set_max(3000);
        let t = Instant::now();
        assert!(!s.wheel(120, 90, t), "already at the top");
        assert!(s.wheel(-120, 90, t + Duration::from_millis(500)));
        assert_eq!(s.target, 90);
        for i in 0..100 {
            s.wheel(-120, 90, t + Duration::from_millis(1000 + 500 * i));
        }
        assert_eq!(s.target, 3000, "never past the end");
        s.jump(99999);
        assert_eq!((s.target, s.px()), (3000, 3000));
        // Content got shorter (an item was taken out): pulled back inside.
        s.set_max(40);
        assert_eq!((s.target, s.px()), (40, 40));
        s.set_max(-5);
        assert_eq!((s.target, s.px(), s.max), (0, 0, 0));
    }

    #[test]
    fn quick_notches_build_speed_and_touchpads_do_not() {
        let mut last = None;
        let t = Instant::now();
        assert_eq!(wheel(&mut last, -120, t).1, 1.0);
        assert!(wheel(&mut last, -120, t + Duration::from_millis(40)).1 > 1.0);
        assert_eq!(wheel(&mut last, 120, t + Duration::from_millis(60)).1, 1.0, "turning back starts over");
        assert_eq!(wheel(&mut last, -13, t + Duration::from_millis(70)), (TAU_PRECISE, 1.0));
    }

    #[test]
    fn thumb_covers_its_share() {
        assert_eq!(thumb(400, 400, 800, 0.0, 32), (0, 200));
        assert_eq!(thumb(400, 400, 800, 400.0, 32), (200, 200), "at the end it touches the bottom");
        assert_eq!(thumb(400, 400, 400_000, 399_600.0, 32), (368, 32), "never thinner than the minimum");
    }
}
