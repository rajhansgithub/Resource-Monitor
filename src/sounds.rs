//! UI sounds (Settings > Appearance > "UI sounds", off by default).
//!
//! Tiny on purpose: each look says what an event sounds like as a few `Voice`s (`looks::Kit::sounds`:
//! a tone with a glide, optional FM, a bit crush and a soft low-pass); this module mixes them to 16-bit
//! mono PCM at 22.05 kHz, wraps that in a WAV image in memory and hands it to `PlaySoundW` with
//! `SND_MEMORY | SND_ASYNC`, so nothing blocks the UI thread and no file or device is opened by us.
//! Rendered sounds are kept (a few KB each, at most look x event of them), so a click costs a map
//! lookup. Nothing runs when the setting is off.

use crate::looks::{SoundEvent, Voice, Wave};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

/// Sample rate of every sound.
pub const RATE: u32 = 22_050;

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ON.store(on, Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Relaxed)
}

/// Mix `voices` to mono 16-bit samples. Pure; the same input always gives the same samples.
pub fn render(voices: &[Voice]) -> Vec<i16> {
    let rate = RATE as f32;
    let end = voices.iter().map(|v| v.at_ms + v.dur_ms).max().unwrap_or(0) as usize * RATE as usize / 1000 + 1;
    let mut mix = vec![0.0f32; end];
    for (vi, v) in voices.iter().enumerate() {
        let start = v.at_ms as usize * RATE as usize / 1000;
        let n = (v.dur_ms as usize * RATE as usize / 1000).max(1);
        let att = ((v.attack_ms.max(1) as usize * RATE as usize) / 1000).max(1);
        let (mut ph, mut ph_m) = (0.0f32, 0.0f32);
        let mut lp = 0.0f32;
        let a_lp = if v.lp_hz > 0.0 { 1.0 - (-std::f32::consts::TAU * v.lp_hz / rate).exp() } else { 1.0 };
        // xorshift noise, a fixed seed per voice: renders are repeatable.
        let mut rng = 0x9E37_79B9u32 ^ (vi as u32).wrapping_mul(0x85EB_CA6B);
        let levels = if v.bits > 0 { ((1u32 << v.bits.min(15)) as f32) / 2.0 } else { 0.0 };
        for k in 0..n {
            let p = k as f32 / n as f32;
            let f = if v.f2 > 0.0 && v.f1 > 0.0 { v.f1 * (v.f2 / v.f1).powf(p) } else { v.f1 };
            ph = (ph + f / rate).fract();
            let x = match v.wave {
                Wave::Sine => {
                    let m = if v.fm_idx > 0.0 && v.fm_ratio > 0.0 {
                        ph_m = (ph_m + f * v.fm_ratio / rate).fract();
                        (v.fm_idx / v.fm_ratio) * (std::f32::consts::TAU * ph_m).sin()
                    } else {
                        0.0
                    };
                    (std::f32::consts::TAU * ph + m).sin()
                }
                Wave::Square => {
                    if ph < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                Wave::Saw => 2.0 * ph - 1.0,
                Wave::Tri => 4.0 * (ph - 0.5).abs() - 1.0,
                Wave::Noise => {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    (rng as f32 / u32::MAX as f32) * 2.0 - 1.0
                }
            };
            lp += a_lp * (x - lp);
            let mut y = if v.lp_hz > 0.0 { lp } else { x };
            if levels > 0.0 {
                y = (y * levels).round() / levels;
            }
            // Linear attack, then a squared fade to zero.
            let env = (k as f32 / att as f32).min(1.0) * (1.0 - p) * (1.0 - p);
            if let Some(m) = mix.get_mut(start + k) {
                *m += y * env * v.gain;
            }
        }
    }
    let peak = mix.iter().fold(0.0f32, |a, &x| a.max(x.abs()));
    let k = if peak > 0.9 { 0.9 / peak } else { 1.0 };
    mix.iter().map(|&x| (x * k * 32767.0).round().clamp(-32767.0, 32767.0) as i16).collect()
}

/// A complete WAV file (RIFF, PCM, mono, 16 bit) around `samples`.
pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() * 2;
    let mut b = Vec::with_capacity(44 + data);
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&((36 + data) as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes()); // PCM
    b.extend_from_slice(&1u16.to_le_bytes()); // mono
    b.extend_from_slice(&RATE.to_le_bytes());
    b.extend_from_slice(&(RATE * 2).to_le_bytes());
    b.extend_from_slice(&2u16.to_le_bytes());
    b.extend_from_slice(&16u16.to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(data as u32).to_le_bytes());
    for s in samples {
        b.extend_from_slice(&s.to_le_bytes());
    }
    b
}

/// The WAV image of `ev` in `look`, rendered once and kept for the life of the process
/// (`PlaySoundW` with `SND_ASYNC` reads the buffer after it returns, so it must not move or drop).
fn image(look: crate::look::Look, ev: SoundEvent) -> &'static [u8] {
    static CACHE: OnceLock<Mutex<HashMap<(usize, SoundEvent), &'static [u8]>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    c.entry((look.idx(), ev)).or_insert_with(|| Box::leak(wav(&render(crate::looks::sounds(look, ev))).into_boxed_slice()))
}

/// Play `ev` in the current look's voice, if UI sounds are on. Returns at once.
pub fn play(ev: SoundEvent) {
    if !enabled() {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
        let w = image(crate::look::current(), ev);
        // SAFETY: `w` is a leaked, immutable WAV image that lives for the process; with SND_MEMORY the
        // first argument is that image, not a name.
        unsafe {
            PlaySoundW(w.as_ptr() as *const u16, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::look::Look;

    #[test]
    fn every_look_event_renders_a_short_clean_wav() {
        use SoundEvent::*;
        for l in Look::ALL {
            for ev in [Click, Toggle(true), Toggle(false), Page, Confirm, Error, Incident, Unlock, Snooze] {
                let s = render(crate::looks::sounds(l, ev));
                assert!(s.len() > 100 && s.len() < RATE as usize, "{l:?} {ev:?}: {} samples", s.len());
                let peak = s.iter().map(|&x| (x as i32).abs()).max().unwrap_or(0);
                assert!(peak > 2000 && peak <= 30000, "{l:?} {ev:?}: peak {peak}");
                // Starts and ends near silence: no click at either end.
                assert!((s[0] as i32).abs() < 4000 && (s[s.len() - 1] as i32).abs() < 2000, "{l:?} {ev:?}: edges");
                let w = wav(&s);
                assert_eq!(&w[..4], b"RIFF");
                assert_eq!(w.len(), 44 + s.len() * 2);
            }
        }
    }

    #[test]
    fn rendering_is_repeatable_and_layers_add_up() {
        let v = [Voice::tone(Wave::Noise, 0.0, 0.0, 20, 0.5)];
        assert_eq!(render(&v), render(&v));
        let one = render(&[Voice::tone(Wave::Sine, 440.0, 0.0, 50, 0.3)]);
        let two = render(&[Voice::tone(Wave::Sine, 440.0, 0.0, 50, 0.3), Voice::tone(Wave::Sine, 440.0, 0.0, 50, 0.3)]);
        let (p1, p2) = (one.iter().map(|&x| x.abs()).max().unwrap(), two.iter().map(|&x| x.abs()).max().unwrap());
        assert!(p2 > p1 && p2 as f32 <= p1 as f32 * 2.05);
    }

    #[test]
    fn off_by_default() {
        assert!(!enabled());
    }
}
