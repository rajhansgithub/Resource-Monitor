//! Flash's sound palette (the prototype's): clicks of noise over a short square thump, FM stabs, stuttering
//! noise bursts for the page slice, 8-bit arpeggios for the wins. Every sound is under half a second.

use super::*;

pub fn sounds(ev: SoundEvent) -> &'static [Voice] {
    use Wave::*;
    // Click: a band of noise and a falling 8-bit thump.
    const CLICK: [Voice; 2] = [Voice::tone(Noise, 3600.0, 1100.0, 35, 0.30).lowpass(6000.0), Voice::tone(Square, 620.0, 240.0, 45, 0.10).crush(5)];
    // Toggle: the thump, then a blip that goes up for on and down for off.
    const ON: [Voice; 2] = [Voice::tone(Sine, 170.0, 58.0, 100, 0.45), Voice::tone(Square, 900.0, 1500.0, 50, 0.07).crush(5).at(10)];
    const OFF: [Voice; 2] = [Voice::tone(Sine, 170.0, 58.0, 100, 0.45), Voice::tone(Square, 520.0, 260.0, 50, 0.07).crush(5).at(10)];
    // Page: the slice stutter, six short bursts.
    const PAGE: [Voice; 6] = [
        Voice::tone(Noise, 5200.0, 0.0, 12, 0.20).lowpass(7000.0),
        Voice::tone(Noise, 900.0, 0.0, 10, 0.16).lowpass(1800.0).at(22),
        Voice::tone(Noise, 6100.0, 0.0, 14, 0.20).lowpass(8000.0).at(46),
        Voice::tone(Noise, 1500.0, 0.0, 10, 0.16).lowpass(2400.0).at(72),
        Voice::tone(Noise, 4300.0, 0.0, 12, 0.18).lowpass(6500.0).at(98),
        Voice::tone(Sine, 110.0, 50.0, 80, 0.30).at(40),
    ];
    // Confirm: two FM notes up.
    const OK: [Voice; 2] = [Voice::tone(Sine, 392.0, 0.0, 110, 0.20).fm(2.0, 2.4), Voice::tone(Sine, 587.0, 0.0, 160, 0.20).fm(2.0, 2.4).at(90)];
    // Error: two low square steps down.
    const ERR: [Voice; 2] = [Voice::tone(Square, 220.0, 0.0, 90, 0.14).crush(4), Voice::tone(Square, 165.0, 0.0, 130, 0.14).crush(4).at(110)];
    // Incident: three FM stabs, the last one longer and higher.
    const INC: [Voice; 3] = [
        Voice::tone(Sine, 220.0, 0.0, 110, 0.22).fm(2.01, 5.0),
        Voice::tone(Sine, 220.0, 0.0, 110, 0.22).fm(2.01, 5.0).at(140),
        Voice::tone(Sine, 330.0, 0.0, 240, 0.22).fm(2.01, 5.0).at(280),
    ];
    // Unlock: a sub drop under a rising 8-bit arpeggio.
    const WIN: [Voice; 6] = [
        Voice::tone(Sine, 100.0, 38.0, 220, 0.50),
        Voice::tone(Sine, 220.0, 0.0, 130, 0.16).fm(2.0, 2.4),
        Voice::tone(Sine, 330.0, 0.0, 130, 0.16).fm(2.0, 2.4).at(70),
        Voice::tone(Sine, 440.0, 0.0, 130, 0.16).fm(2.0, 2.4).at(140),
        Voice::tone(Sine, 659.0, 0.0, 130, 0.16).fm(2.0, 2.4).at(210),
        Voice::tone(Sine, 880.0, 0.0, 260, 0.16).fm(2.0, 2.4).at(280),
    ];
    // Snooze: the cold pair, a half step apart.
    const SNZ: [Voice; 3] = [
        Voice::tone(Sine, 932.0, 0.0, 320, 0.10),
        Voice::tone(Sine, 988.0, 0.0, 320, 0.10),
        Voice::tone(Tri, 466.0, 0.0, 280, 0.08).lowpass(2000.0),
    ];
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
