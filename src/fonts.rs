//! Fonts that ship inside the exe (SIL Open Font License, see res/fonts):
//! JetBrains Mono (labels, ids, Lime Terminal), Barlow Semi Condensed
//! (Tactile Hardware) and Inter (Warm Bento). All are hinted TrueType, so
//! small labels stay sharp in GDI. They are loaded privately for this process
//! with AddFontMemResourceEx: nothing is installed on the system.
//!
//! 2.32 added the faces of the five new looks (`EXTRA`): Martian Mono (Lime
//! Terminal Upgraded), Archivo Narrow and VT323 (Tactile Hardware Upgraded),
//! Bricolage Grotesque and Figtree (Warm Bento Upgraded), Azeret Mono and Saira
//! Condensed (Signal HUD), Unbounded, Archivo and IBM Plex Mono (Flash
//! Protocol). They are static Latin subsets cut from the Google Fonts variable
//! files (IBM Plex Mono and Saira Condensed are the unmodified files: their
//! licences reserve the names). They load the first time a new look is drawn
//! (`ready_extra`), so the old three looks start exactly as fast as before.
//!
//! GDI only groups Regular and Bold under one family name; Light, Medium and
//! SemiBold are families of their own ("Inter SemiBold"). `pick` maps the
//! family + weight the looks ask for to the bundled face that is closest, so
//! GDI never fakes a weight by smearing the regular outlines.

use std::sync::OnceLock;

pub const MONO: &str = "JetBrains Mono";
pub const DIN: &str = "Barlow Semi Condensed";
pub const SANS: &str = "Inter";

// The faces of the 2.32 looks (family names; `pick` maps family + weight to a file).
pub const TERM: &str = "Martian Mono";
/// Martian Mono squeezed to 84 % width (the prototype sets its UI at font-stretch 80 to 86 %); Lime Terminal Upgraded's face.
pub const TERMC: &str = "Martian Mono Tight";
pub const NARROW: &str = "Archivo Narrow";
pub const LCD: &str = "VT323";
pub const BRIC: &str = "Bricolage Grotesque";
pub const FIG: &str = "Figtree";
pub const AZERET: &str = "Azeret Mono";
pub const SAIRA: &str = "Saira Condensed";
pub const UNB: &str = "Unbounded";
pub const ARCH: &str = "Archivo";
pub const ARCH_COND: &str = "Archivo Condensed";
pub const ARCH_EXP: &str = "Archivo Expanded";
pub const PLEX: &str = "IBM Plex Mono";

/// (family, weight, GDI face name, file bytes).
const FACES: &[(&str, i32, &str, &[u8])] = &[
    (MONO, 300, "JetBrains Mono Light", include_bytes!("../res/fonts/JetBrainsMono-Light.ttf")),
    (MONO, 400, "JetBrains Mono", include_bytes!("../res/fonts/JetBrainsMono-Regular.ttf")),
    (MONO, 600, "JetBrains Mono SemiBold", include_bytes!("../res/fonts/JetBrainsMono-SemiBold.ttf")),
    (DIN, 400, "Barlow Semi Condensed", include_bytes!("../res/fonts/BarlowSemiCondensed-Regular.ttf")),
    (DIN, 500, "Barlow Semi Condensed Medium", include_bytes!("../res/fonts/BarlowSemiCondensed-Medium.ttf")),
    (DIN, 600, "Barlow Semi Condensed SemiBold", include_bytes!("../res/fonts/BarlowSemiCondensed-SemiBold.ttf")),
    (SANS, 300, "Inter Light", include_bytes!("../res/fonts/Inter-Light.ttf")),
    (SANS, 400, "Inter", include_bytes!("../res/fonts/Inter-Regular.ttf")),
    (SANS, 600, "Inter SemiBold", include_bytes!("../res/fonts/Inter-SemiBold.ttf")),
    (SANS, 700, "Inter", include_bytes!("../res/fonts/Inter-Bold.ttf")),
];

/// The faces of the five 2.32 looks, (family, weight, GDI face name, file bytes). Face names are the
/// fonts' own name-table entries (a weight other than Regular / Bold is a family of its own to GDI).
const EXTRA: &[(&str, i32, &str, &[u8])] = &[
    (TERM, 300, "Martian Mono Light", include_bytes!("../res/fonts/MartianMono-Light.ttf")),
    (TERM, 400, "Martian Mono", include_bytes!("../res/fonts/MartianMono-Regular.ttf")),
    (TERM, 700, "Martian Mono", include_bytes!("../res/fonts/MartianMono-Bold.ttf")),
    (TERMC, 300, "Martian Mono Tight Light", include_bytes!("../res/fonts/MartianMonoCond-Light.ttf")),
    (TERMC, 400, "Martian Mono Tight", include_bytes!("../res/fonts/MartianMonoCond-Regular.ttf")),
    (TERMC, 700, "Martian Mono Tight", include_bytes!("../res/fonts/MartianMonoCond-Bold.ttf")),
    (NARROW, 400, "Archivo Narrow", include_bytes!("../res/fonts/ArchivoNarrow-Regular.ttf")),
    (NARROW, 600, "Archivo Narrow SemiBold", include_bytes!("../res/fonts/ArchivoNarrow-SemiBold.ttf")),
    (NARROW, 700, "Archivo Narrow", include_bytes!("../res/fonts/ArchivoNarrow-Bold.ttf")),
    (LCD, 400, "VT323", include_bytes!("../res/fonts/VT323-Regular.ttf")),
    (BRIC, 700, "Bricolage Grotesque", include_bytes!("../res/fonts/BricolageGrotesque-Bold.ttf")),
    (BRIC, 800, "Bricolage Grotesque ExtraBold", include_bytes!("../res/fonts/BricolageGrotesque-ExtraBold.ttf")),
    (FIG, 500, "Figtree Medium", include_bytes!("../res/fonts/Figtree-Medium.ttf")),
    (FIG, 600, "Figtree SemiBold", include_bytes!("../res/fonts/Figtree-SemiBold.ttf")),
    (FIG, 700, "Figtree", include_bytes!("../res/fonts/Figtree-Bold.ttf")),
    (FIG, 800, "Figtree ExtraBold", include_bytes!("../res/fonts/Figtree-ExtraBold.ttf")),
    (AZERET, 400, "Azeret Mono", include_bytes!("../res/fonts/AzeretMono-Regular.ttf")),
    (AZERET, 500, "Azeret Mono Medium", include_bytes!("../res/fonts/AzeretMono-Medium.ttf")),
    (AZERET, 700, "Azeret Mono", include_bytes!("../res/fonts/AzeretMono-Bold.ttf")),
    (SAIRA, 500, "Saira Condensed Medium", include_bytes!("../res/fonts/SairaCondensed-Medium.ttf")),
    (SAIRA, 600, "Saira Condensed SemiBold", include_bytes!("../res/fonts/SairaCondensed-SemiBold.ttf")),
    (UNB, 700, "Unbounded", include_bytes!("../res/fonts/Unbounded-Bold.ttf")),
    (UNB, 800, "Unbounded ExtraBold", include_bytes!("../res/fonts/Unbounded-ExtraBold.ttf")),
    (ARCH, 500, "Archivo Medium", include_bytes!("../res/fonts/Archivo-Medium.ttf")),
    (ARCH, 700, "Archivo", include_bytes!("../res/fonts/Archivo-Bold.ttf")),
    (ARCH_COND, 900, "Archivo Condensed Black", include_bytes!("../res/fonts/ArchivoCondensed-Black.ttf")),
    (ARCH_EXP, 800, "Archivo Expanded ExtraBold", include_bytes!("../res/fonts/ArchivoExpanded-ExtraBold.ttf")),
    (PLEX, 500, "IBM Plex Mono Medium", include_bytes!("../res/fonts/IBMPlexMono-Medium.ttf")),
    (PLEX, 700, "IBM Plex Mono", include_bytes!("../res/fonts/IBMPlexMono-Bold.ttf")),
];

#[cfg(windows)]
fn load(list: &[(&str, i32, &str, &[u8])]) -> bool {
    use windows_sys::Win32::Graphics::Gdi::AddFontMemResourceEx;
    list.iter().all(|&(_, _, _, data)| {
        let mut n = 0u32;
        let h = unsafe { AddFontMemResourceEx(data.as_ptr() as *const _, data.len() as u32, std::ptr::null(), &mut n) };
        !h.is_null() && n > 0
    })
}

/// Load the bundled fonts once. True when all of them loaded.
pub fn ready() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        #[cfg(windows)]
        {
            load(FACES)
        }
        #[cfg(not(windows))]
        false
    })
}

/// Load the faces of the 2.32 looks (once, the first time one is asked for). False when any failed:
/// those looks then use their family's faces.
pub fn ready_extra() -> bool {
    static OK: OnceLock<bool> = OnceLock::new();
    *OK.get_or_init(|| {
        #[cfg(windows)]
        {
            ready() && load(EXTRA)
        }
        #[cfg(not(windows))]
        false
    })
}

/// Every table: the original faces, then the 2.32 ones.
fn all() -> impl Iterator<Item = &'static (&'static str, i32, &'static str, &'static [u8])> {
    FACES.iter().chain(EXTRA.iter())
}

/// The bundled files of `family` as (weight, bytes), for pages that load them themselves (God's Eye View).
pub fn family_files(family: &str) -> Vec<(i32, &'static [u8])> {
    all().filter(|f| f.0.eq_ignore_ascii_case(family)).map(|f| (f.1, f.3)).collect()
}

fn is_extra(family: &str) -> bool {
    EXTRA.iter().any(|&(fam, ..)| fam.eq_ignore_ascii_case(family))
}

/// The GDI face name and weight to ask for when a look wants `family` at
/// `weight`. Other families pass through unchanged. A tie goes to the
/// heavier face.
pub fn pick<'a>(family: &'a str, weight: i32) -> (&'a str, i32) {
    let mut best: Option<(i32, &'static str, i32)> = None;
    for &(fam, w, face, _) in all() {
        if !fam.eq_ignore_ascii_case(family) {
            continue;
        }
        let d = (w - weight).abs() * 2 - (w > weight) as i32;
        if best.is_none_or(|(bd, _, _)| d < bd) {
            best = Some((d, face, w));
        }
    }
    let loaded = if is_extra(family) { ready_extra() } else { ready() };
    match best {
        Some((_, face, w)) if loaded => (face, w),
        _ => (family, weight),
    }
}

/// True for the face names `pick` hands out.
pub fn is_bundled(face: &str) -> bool {
    all().any(|&(_, _, f, _)| f.eq_ignore_ascii_case(face))
}

/// The family and weight behind a GDI face name `pick` handed out
/// ("Inter SemiBold" -> Inter 600). DirectWrite groups the files by family.
pub fn family_of(face: &str, weight: i32) -> Option<(&'static str, i32)> {
    all()
        .filter(|&&(_, _, f, _)| f.eq_ignore_ascii_case(face))
        .min_by_key(|&&(_, w, _, _)| (w - weight).abs())
        .map(|&(fam, w, _, _)| (fam, w))
}

/// Every bundled font file.
pub fn files() -> impl Iterator<Item = &'static [u8]> {
    all().map(|&(_, _, _, d)| d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_nearest_real_weight() {
        assert!(ready(), "bundled fonts did not load");
        assert_eq!(pick(MONO, 600), ("JetBrains Mono SemiBold", 600));
        assert_eq!(pick(MONO, 300), ("JetBrains Mono Light", 300));
        assert_eq!(pick(MONO, 500), ("JetBrains Mono SemiBold", 600));
        assert_eq!(pick(MONO, 700), ("JetBrains Mono SemiBold", 600));
        assert_eq!(pick(SANS, 700), ("Inter", 700));
        assert_eq!(pick(SANS, 650), ("Inter", 700));
        assert_eq!(pick(DIN, 450), ("Barlow Semi Condensed Medium", 500));
        assert_eq!(pick("Segoe UI", 600), ("Segoe UI", 600));
        assert!(ready_extra(), "the 2.32 fonts did not load");
        assert_eq!(pick(UNB, 800), ("Unbounded ExtraBold", 800));
        assert_eq!(pick(UNB, 400), ("Unbounded", 700));
        assert_eq!(pick(ARCH_COND, 900), ("Archivo Condensed Black", 900));
        assert_eq!(pick(FIG, 400), ("Figtree Medium", 500));
        assert_eq!(pick(TERM, 700), ("Martian Mono", 700));
        assert_eq!(pick(SAIRA, 600), ("Saira Condensed SemiBold", 600));
    }

    /// GDI must find every bundled face by name, at its own weight.
    #[test]
    fn gdi_finds_every_bundled_face() {
        use windows_sys::Win32::Graphics::Gdi::*;
        assert!(ready() && ready_extra());
        for &(_, w, face, _) in all() {
            let f = crate::render::create_font(14, w, face, true);
            let dc = unsafe { CreateCompatibleDC(std::ptr::null_mut()) };
            let old = unsafe { SelectObject(dc, f) };
            let mut buf = [0u16; 64];
            let n = unsafe { GetTextFaceW(dc, buf.len() as i32, buf.as_mut_ptr()) };
            let mut tm: TEXTMETRICW = unsafe { std::mem::zeroed() };
            unsafe { GetTextMetricsW(dc, &mut tm) };
            unsafe {
                SelectObject(dc, old);
                DeleteObject(f);
                DeleteDC(dc);
            }
            let got = String::from_utf16_lossy(&buf[..(n.max(1) - 1) as usize]);
            assert_eq!(got, face, "asked for {face}");
            assert_eq!(tm.tmWeight, w, "{face} weight");
        }
    }
}
