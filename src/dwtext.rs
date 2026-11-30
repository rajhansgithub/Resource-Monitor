//! Text rasterising with DirectWrite + Direct2D, the engine browsers use on
//! Windows. GDI snaps every glyph to whole pixels and hints stems to the
//! pixel grid, so small Inter / Barlow / JetBrains labels came out cramped
//! and blocky next to the same words in a web preview. DirectWrite keeps
//! the font's real spacing (fractional advances, kerning) and smooths in
//! both directions.
//!
//! Fonts are still chosen as GDI `HFONT`s everywhere (`render::create_font`);
//! this module reads each font's LOGFONT and builds the matching DirectWrite
//! text format. The bundled fonts (src/fonts.rs) are loaded into a private
//! DirectWrite collection from the same bytes. When anything here fails
//! (old Windows, a face DirectWrite cannot find) callers fall back to GDI.

use std::cell::RefCell;
use std::collections::HashMap;
use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::{BOOL, RECT};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_sys::Win32::Graphics::Gdi::{GetObjectW, HDC, HFONT, LOGFONTW};

/// One laid-out string.
pub struct Layout {
    layout: IDWriteTextLayout,
    /// Advance width, trailing spaces included.
    pub width: f32,
    /// Distance from the layout's top to the first baseline.
    pub baseline: f32,
}

struct Engine {
    dw: IDWriteFactory,
    bundled: Option<IDWriteFontCollection>,
    system: Option<IDWriteFontCollection>,
    d2d: ID2D1Factory,
    /// Software DC target, rebound to whichever DC is drawn on.
    rt: Option<ID2D1DCRenderTarget>,
    /// Coverage params: gamma 1, no contrast boost (the canvas applies its
    /// own curve per text colour). `None` = Direct2D defaults (direct draws).
    linear: Option<IDWriteRenderingParams>,
    /// Text format per LOGFONT (None = DirectWrite has no such face).
    formats: HashMap<Vec<u8>, Option<IDWriteTextFormat>>,
}

thread_local! {
    static ENGINE: RefCell<Option<Option<Engine>>> = const { RefCell::new(None) };
}

fn wstr(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

impl Engine {
    fn new() -> Option<Engine> {
        unsafe {
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED).ok()?;
            let bundled = Self::bundled(&dw);
            let mut system = None;
            dw.GetSystemFontCollection(&mut system, false).ok()?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let linear = dw
                .cast::<IDWriteFactory1>()
                .ok()
                .and_then(|f| f.CreateCustomRenderingParams(1.0, 0.0, 0.0, 0.0, DWRITE_PIXEL_GEOMETRY_FLAT, DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC).ok())
                .and_then(|p| p.cast::<IDWriteRenderingParams>().ok());
            Some(Engine { dw, bundled, system, d2d, rt: None, linear, formats: HashMap::new() })
        }
    }

    /// The bundled fonts as a private collection (Windows 10 1703+).
    fn bundled(dw: &IDWriteFactory) -> Option<IDWriteFontCollection> {
        unsafe {
            let f5: IDWriteFactory5 = dw.cast().ok()?;
            let loader = f5.CreateInMemoryFontFileLoader().ok()?;
            f5.RegisterFontFileLoader(&loader).ok()?;
            let builder = f5.CreateFontSetBuilder().ok()?;
            for data in crate::fonts::files() {
                // No owner: the loader keeps its own copy of the bytes.
                let file = loader.CreateInMemoryFontFileReference(&f5, data.as_ptr() as *const _, data.len() as u32, None).ok()?;
                builder.AddFontFile(&file).ok()?;
            }
            let set = builder.CreateFontSet().ok()?;
            let coll = f5.CreateFontCollectionFromFontSet(&set).ok()?;
            coll.cast().ok()
        }
    }

    fn has(coll: &IDWriteFontCollection, family: &str) -> bool {
        let w = wstr(family);
        let (mut i, mut ok) = (0u32, BOOL(0));
        unsafe { coll.FindFamilyName(PCWSTR(w.as_ptr()), &mut i, &mut ok) }.is_ok() && ok.as_bool()
    }

    fn format(&mut self, font: HFONT) -> Option<IDWriteTextFormat> {
        let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
        let n = unsafe { GetObjectW(font, std::mem::size_of::<LOGFONTW>() as i32, &mut lf as *mut _ as *mut core::ffi::c_void) };
        if n <= 0 {
            return None;
        }
        let key = unsafe { std::slice::from_raw_parts(&lf as *const LOGFONTW as *const u8, n as usize) }.to_vec();
        if let Some(f) = self.formats.get(&key) {
            return f.clone();
        }
        let f = self.make_format(&lf);
        self.formats.insert(key, f.clone());
        f
    }

    fn make_format(&self, lf: &LOGFONTW) -> Option<IDWriteTextFormat> {
        let len = lf.lfFaceName.iter().position(|&c| c == 0).unwrap_or(lf.lfFaceName.len());
        let face = String::from_utf16_lossy(&lf.lfFaceName[..len]);
        // A negative height is the em size in pixels (what create_font asks for).
        let size = lf.lfHeight.unsigned_abs().max(1) as f32;
        let (family, weight, coll) = match crate::fonts::family_of(&face, lf.lfWeight) {
            Some((fam, w)) => (fam, w, self.bundled.as_ref()?),
            None => (face.as_str(), lf.lfWeight, self.system.as_ref()?),
        };
        // Files without a typographic family name group by their base name
        // and tell widths apart by stretch: "Barlow Semi Condensed" is listed
        // as "Barlow", semi-condensed.
        let mut stretch = DWRITE_FONT_STRETCH_NORMAL;
        let mut family = family;
        if !Self::has(coll, family) {
            const WIDTHS: [(&str, DWRITE_FONT_STRETCH); 6] = [
                (" Semi Condensed", DWRITE_FONT_STRETCH_SEMI_CONDENSED),
                (" Extra Condensed", DWRITE_FONT_STRETCH_EXTRA_CONDENSED),
                (" Condensed", DWRITE_FONT_STRETCH_CONDENSED),
                (" Semi Expanded", DWRITE_FONT_STRETCH_SEMI_EXPANDED),
                (" Expanded", DWRITE_FONT_STRETCH_EXPANDED),
                (" Narrow", DWRITE_FONT_STRETCH_CONDENSED),
            ];
            let (base, st) = WIDTHS.iter().find_map(|&(w, st)| family.strip_suffix(w).map(|b| (b, st)))?;
            if !Self::has(coll, base) {
                return None;
            }
            family = base;
            stretch = st;
        }
        let fam = wstr(family);
        let loc = wstr("en-us");
        let style = if lf.lfItalic != 0 { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
        unsafe {
            let f = self
                .dw
                .CreateTextFormat(PCWSTR(fam.as_ptr()), coll, DWRITE_FONT_WEIGHT(weight.clamp(1, 999)), style, stretch, size, PCWSTR(loc.as_ptr()))
                .ok()?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP).ok()?;
            Some(f)
        }
    }

    fn layout(&mut self, font: HFONT, s: &str, max_w: Option<f32>) -> Option<Layout> {
        let fmt = self.format(font)?;
        let ws: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let layout = self.dw.CreateTextLayout(&ws, &fmt, max_w.unwrap_or(1.0e5), 1.0e5).ok()?;
            if max_w.is_some() {
                // Wrapped block: break at words, "…" where the last line runs out.
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
                let sign = self.dw.CreateEllipsisTrimmingSign(&layout).ok()?;
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                layout.SetTrimming(&trim, &sign).ok()?;
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m).ok()?;
            let mut lines = [DWRITE_LINE_METRICS::default(); 1];
            let mut count = 0u32;
            // A short buffer reports "not sufficient buffer" but fills line 0.
            let _ = layout.GetLineMetrics(Some(&mut lines), &mut count);
            Some(Layout { layout, width: m.widthIncludingTrailingWhitespace, baseline: lines[0].baseline })
        }
    }

    fn target(&mut self) -> Option<ID2D1DCRenderTarget> {
        if self.rt.is_none() {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            self.rt = unsafe { self.d2d.CreateDCRenderTarget(&props) }.ok();
        }
        self.rt.clone()
    }

    /// Draw `l` with its layout box's top-left at (x, y) on `dc`, inside
    /// `bounds`. `coverage`: clear `bounds` to black and draw white with
    /// linear params (the result is pure coverage); else blend `rgb` onto
    /// what is there.
    fn draw(&mut self, dc: HDC, bounds: RECT, l: &Layout, x: f32, y: f32, rgb: (u8, u8, u8), coverage: bool) -> bool {
        let Some(rt) = self.target() else { return false };
        let linear = self.linear.clone();
        unsafe {
            if rt.BindDC(windows::Win32::Graphics::Gdi::HDC(dc), &bounds).is_err() {
                return false;
            }
            let c = |v: u8| v as f32 / 255.0;
            let col = D2D1_COLOR_F { r: c(rgb.0), g: c(rgb.1), b: c(rgb.2), a: 1.0 };
            let Ok(brush) = rt.CreateSolidColorBrush(&col, None) else { return false };
            rt.BeginDraw();
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            if coverage {
                if let Some(p) = &linear {
                    rt.SetTextRenderingParams(p);
                }
                rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }));
            } else {
                rt.SetTextRenderingParams(None);
            }
            let origin = D2D_POINT_2F { x: x - bounds.left as f32, y: y - bounds.top as f32 };
            rt.DrawTextLayout(origin, &l.layout, &brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
            rt.EndDraw(None, None).is_ok()
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Tests: draw this thread's text the old GDI way (before/after dumps).
    pub static OFF: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut Engine) -> Option<R>) -> Option<R> {
    #[cfg(test)]
    if OFF.get() {
        return None;
    }
    ENGINE.with(|e| {
        let mut e = e.borrow_mut();
        e.get_or_insert_with(Engine::new).as_mut().and_then(f)
    })
}

/// `s` laid out on one line in `font`; None when DirectWrite cannot do it.
pub fn layout(font: HFONT, s: &str) -> Option<Layout> {
    with(|e| e.layout(font, s, None))
}

/// `s` word-wrapped to `max_w` (ellipsized past what fits when drawn).
pub fn layout_wrapped(font: HFONT, s: &str, max_w: f32) -> Option<Layout> {
    with(|e| e.layout(font, s, Some(max_w)))
}

/// White-on-black coverage of `l` into `dc` (a 32-bit DIB), its baseline at
/// `baseline`, its left edge at `x`. Only `bounds` is touched.
pub fn coverage(dc: HDC, bounds: (i32, i32, i32, i32), l: &Layout, x: i32, baseline: i32) -> bool {
    let r = RECT { left: bounds.0, top: bounds.1, right: bounds.2, bottom: bounds.3 };
    with(|e| e.draw(dc, r, l, x as f32, baseline as f32 - l.baseline, (255, 255, 255), true).then_some(())).is_some()
}

/// Draw `l` in `rgb` straight onto `dc` (opaque GDI windows), its top-left
/// at (x, y), clipped to `bounds`.
pub fn draw(dc: HDC, bounds: (i32, i32, i32, i32), l: &Layout, x: i32, y: i32, rgb: (u8, u8, u8)) -> bool {
    let r = RECT { left: bounds.0, top: bounds.1, right: bounds.2, bottom: bounds.3 };
    with(|e| e.draw(dc, r, l, x as f32, y as f32, rgb, false).then_some(())).is_some()
}

/// True when this thread's engine came up with the bundled collection.
#[cfg(test)]
pub fn has_bundled() -> bool {
    with(|e| e.bundled.as_ref().map(|_| ())).is_some()
}
