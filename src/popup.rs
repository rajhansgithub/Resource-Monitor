//! Hover / click details panel.

use crate::app::{accent, App, HIST};
use crate::fmt;
use crate::render::{create_font, Canvas, Rgba};
use crate::settings::Metric;
use crate::taskbar::Edge;
use crate::usage;
use crate::util::*;
use std::cell::Cell;
use std::collections::VecDeque;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ResourceMonitor.Popup";

pub struct Pal {
    pub bg: Rgba,
    pub card: Rgba,
    pub chip: Rgba,
    pub border: Rgba,
    pub track: Rgba,
    pub fg: Rgba,
    pub dim: Rgba,
    pub line: Rgba,
}

/// Colours of the current look (`look::tokens`), light or dark.
pub fn palette(dark: bool) -> Pal {
    let t = crate::look::tokens(dark);
    Pal {
        bg: t.bg,
        card: t.panel,
        chip: t.raised,
        border: t.border,
        track: t.track,
        fg: t.fg,
        dim: t.dim,
        line: t.border,
    }
}

/// Semi-transparent variant for the acrylic backdrop: the window background is
/// fully transparent (the backdrop shows through), cards stay mostly opaque so
/// text remains legible.
fn translucent(p: Pal, dark: bool) -> Pal {
    let (card_a, chip_a) = if dark { (191, 170) } else { (217, 190) }; // cards ~0.75 / 0.85
    Pal { bg: Rgba(0, 0, 0, 0), card: p.card.with_a(card_a), chip: p.chip.with_a(chip_a), ..p }
}

pub fn style_window(hwnd: HWND, dark: bool) {
    unsafe {
        let d: i32 = dark as i32;
        DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, &d as *const i32 as _, 4);
        let round: i32 = DWMWCP_ROUND;
        DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &round as *const i32 as _, 4);
        // Title bar and border in the look's base colours (Windows 11; ignored before).
        let t = crate::look::tokens(dark);
        for (attr, c) in [(DWMWA_CAPTION_COLOR, t.bg), (DWMWA_TEXT_COLOR, t.fg), (DWMWA_BORDER_COLOR, t.border)] {
            let v: u32 = c.colorref();
            DwmSetWindowAttribute(hwnd, attr as u32, &v as *const u32 as _, 4);
        }
    }
}

/// Windows build number (0 when unknown); `GetVersionEx` lies without a manifest.
fn build_number() -> u32 {
    static B: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *B.get_or_init(|| unsafe {
        let lib = GetModuleHandleW(wide("ntdll.dll").as_ptr());
        if lib.is_null() {
            return 0;
        }
        let Some(f) = GetProcAddress(lib, b"RtlGetVersion\0".as_ptr()) else { return 0 };
        let f: unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32 = std::mem::transmute(f);
        let mut v: OSVERSIONINFOW = std::mem::zeroed();
        v.dwOSVersionInfoSize = std::mem::size_of::<OSVERSIONINFOW>() as u32;
        if f(&mut v) == 0 {
            v.dwBuildNumber
        } else {
            0
        }
    })
}

/// Window styling for the details panel. Returns true when the native acrylic
/// backdrop (Windows 11, build 22000+) is active: the caller then paints a
/// transparent background with correct premultiplied alpha.
pub fn style_popup(hwnd: HWND, dark: bool) -> bool {
    style_window(hwnd, dark);
    // Windows draws the Mica/Acrylic *system backdrop* only for the active
    // window; this panel never takes focus (so you keep yours), which made it
    // fall back to flat grey. The accent-policy acrylic blur — what the
    // taskbar and Start use — stays frosted while inactive. Win10 1803+.
    // The looks paint their own solid base (charcoal, cream, greige): no
    // acrylic blur behind the panel.
    let _ = (hwnd, build_number);
    false
}

#[allow(dead_code)]
/// Acrylic blur behind the whole window via SetWindowCompositionAttribute
/// (user32, resolved at run time). Pixels with alpha 0 show the blur.
unsafe fn acrylic_accent(hwnd: HWND, dark: bool) -> bool {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        /// 0xAABBGGRR tint.
        color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionData {
        attribute: u32,
        data: *mut core::ffi::c_void,
        size: usize,
    }
    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> i32;
    const WCA_ACCENT_POLICY: u32 = 19;
    const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;
    let user32 = GetModuleHandleW(wide("user32.dll").as_ptr());
    if user32.is_null() {
        return false;
    }
    let Some(f) = GetProcAddress(user32, b"SetWindowCompositionAttribute\0".as_ptr()) else { return false };
    let set: SetWca = std::mem::transmute(f);
    // Same tint strength as Windows flyouts: dark #202020 / light #F3F3F3 at ~70%.
    // Light: eggshell #EFEADF, a little stronger so the warm tone carries.
    let tint = if dark { 0xB320_2020u32 } else { 0xC8DF_EAEFu32 };
    let mut policy = AccentPolicy { state: ACCENT_ENABLE_ACRYLICBLURBEHIND, flags: 2, color: tint, animation: 0 };
    let mut data = CompositionData {
        attribute: WCA_ACCENT_POLICY,
        data: &mut policy as *mut AccentPolicy as *mut _,
        size: std::mem::size_of::<AccentPolicy>(),
    };
    set(hwnd, &mut data) != 0
}

pub struct Fonts {
    pub small: HFONT,
    pub normal: HFONT,
    pub bold: HFONT,
    pub mid: HFONT,
    pub big: HFONT,
    pub caps: HFONT,
    pub scale: f32,
    /// The look the faces were picked for (rebuilt when it changes).
    pub look: crate::look::Look,
}

impl Fonts {
    /// ClearType fonts for opaque GDI painting.
    pub fn new(scale: f32) -> Fonts {
        Self::make(scale, false)
    }
    /// Grayscale-AA fonts for the software canvas.
    pub fn gray(scale: f32) -> Fonts {
        Self::make(scale, true)
    }
    fn make(scale: f32, gray: bool) -> Fonts {
        Self::make_for(scale, gray, crate::look::current())
    }

    /// The fonts `look` draws the popup with (tests build every look's).
    pub(crate) fn make_for(scale: f32, gray: bool, look: crate::look::Look) -> Fonts {
        let px = |v: f32| (v * scale).round() as i32;
        let fc = crate::look::faces_for(look);
        let f = fc.ui;
        Fonts {
            small: create_font(px(11.0), 400, f, gray),
            normal: create_font(px(12.5), 400, f, gray),
            bold: create_font(px(12.5), 600, f, gray),
            mid: create_font(px(15.0), 600, fc.num, gray),
            big: create_font(px(20.0), fc.num_weight.max(500), fc.num, gray),
            caps: create_font(px(10.0), 600, fc.mono, gray),
            scale,
            look,
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for f in [self.small, self.normal, self.bold, self.mid, self.big, self.caps] {
                DeleteObject(f);
            }
        }
    }
}

pub fn register(hinst: HINSTANCE) {
    unsafe {
        let cls = wide(CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_DROPSHADOW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: cls.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
    }
}

pub fn create(hinst: HINSTANCE, owner: HWND) -> HWND {
    let cls = wide(CLASS);
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            cls.as_ptr(),
            cls.as_ptr(),
            WS_POPUP,
            0,
            0,
            10,
            10,
            owner,
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    }
}

/// What a region of the panel does. Regions are recorded while painting
/// (`App::popup_hits`); later entries sit on top of earlier ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupHit {
    /// Chart time range in seconds.
    Range(usize),
    /// CPU / memory / GPU: open Task Manager.
    TaskMgr,
    /// Disk card: open Resource Monitor.
    ResMon,
    /// Network card: Windows data usage settings.
    NetSettings,
    /// Data usage card: our own usage report.
    UsageReport,
    /// Top data today: opens the Data by app page.
    DataUse,
    /// A row of a top-process list (right-click for actions).
    Proc(u32),
    /// Top-process list tab: 0 CPU, 1 memory, 2 disk I/O.
    TopTab(u8),
    /// Panel title: opens the Monitor page.
    Monitor,
    /// A chart (hover tooltip only; clicks fall through to the card below).
    Chart,
    /// Tiles as ring gauges (false) or lit part icons (true).
    TileStyle(bool),
    /// A picked Monitor item: opens its device page (None = the overview).
    Dev(Option<crate::sensors::deep::Dev>),
}

const RANGES: [(&str, usize); 3] = [("1m", 60), ("5m", 300), ("1h", 3600)];

fn scale(a: &App) -> f32 {
    a.anchor().map_or(1.0, |x| x.2)
}

fn sc(a: &App, v: f32) -> i32 {
    (v * scale(a)).round() as i32
}

/// Clamp that never panics when the box is larger than the range.
fn fit(v: i32, lo: i32, hi: i32) -> i32 {
    v.min(hi).max(lo)
}

// Section heights (px at 96 dpi). `size` and `paint` share these.
const PAD: f32 = 12.0;
const GAP: f32 = 8.0;
const W: f32 = 392.0;
/// Header row: the logo square, two lines of name beside it, chips on the right.
const HEADER: f32 = 32.0;
const RINGS: f32 = 146.0;
/// Network and disk cards: dial, two values, mirror chart.
const DIAL_CARD: f32 = 92.0;
/// Extra disk card height for the drive-space cells.
const DISK_SPACE: f32 = 20.0;
const USAGE: f32 = 84.0;
const CAP: f32 = 24.0;
/// Days of history in the data usage bars.
const USAGE_DAYS: usize = 14;
const PROC_ROW: f32 = 22.0;
/// Apps in "Top data today".
const TOP_DATA: usize = 3;
const PROCS: f32 = 36.0 + 5.0 * PROC_ROW + 4.0;
/// Dials sweep 240°, open at the bottom (radians clockwise from 3 o'clock).
const DIAL_A0: f32 = std::f32::consts::PI * 0.75;
const DIAL_SPAN: f32 = std::f32::consts::PI * 1.5;

/// Between the window and the taskbar strip it opens from: the same px at every DPI.
const TASKBAR_GAP: i32 = 5;

/// Height of "Top data today" with `n` apps (px at 96 dpi).
fn top_data_h(n: usize) -> f32 {
    34.0 + n as f32 * PROC_ROW + 6.0
}

fn has_space(a: &App) -> bool {
    a.snap.disk_used_pct.is_some() && a.snap.disk_total > 0
}

/// The ring gauge picked for the hover window (`Settings::hover_items`). Disk active time takes
/// the GPU's place on a PC without a GPU.
fn gauge_shown(a: &App, m: Metric) -> bool {
    use crate::settings::*;
    match m {
        Metric::Cpu => a.s.hover(HOVER_CPU),
        Metric::Ram => a.s.hover(HOVER_MEM),
        Metric::Gpu => a.s.hover(HOVER_GPU),
        _ => a.s.hover(HOVER_DISK),
    }
}

/// Ring gauges the hover window shows, in order.
fn gauge_metrics(a: &App) -> Vec<Metric> {
    let s = &a.snap;
    let mut v = vec![Metric::Cpu, Metric::Ram];
    if s.gpu.is_some() {
        v.push(Metric::Gpu);
    } else if s.disk_active.is_some() {
        v.push(Metric::DiskActive);
    }
    v.retain(|m| gauge_shown(a, *m));
    v
}

/// Height of everything the window shows, px: it scrolls when that does not fit (`size`).
fn natural_h(a: &App) -> i32 {
    use crate::settings::*;
    let mut h = PAD + HEADER + PAD;
    let mut card = |v: f32| h += GAP + v;
    if !gauge_metrics(a).is_empty() {
        card(RINGS);
    }
    if a.s.hover(HOVER_NET) {
        card(DIAL_CARD);
    }
    if a.s.hover(HOVER_DISK) {
        card(DIAL_CARD + if has_space(a) { DISK_SPACE } else { 0.0 });
    }
    if a.s.hover(HOVER_USAGE) {
        card(USAGE + if a.s.data_cap_gb > 0.0 { CAP } else { 0.0 });
        let n = crate::appuse::top_today(TOP_DATA).len();
        if n > 0 {
            card(top_data_h(n));
        }
    }
    if a.s.hover(HOVER_TOP) {
        card(PROCS);
    }
    let more = a.popup_board.as_ref().map_or(0, |b| b.h);
    sc(a, h) + if more > 0 { sc(a, GAP) + more } else { 0 }
}

fn size(a: &App) -> (i32, i32) {
    let room = max_h(a).unwrap_or(i32::MAX);
    (sc(a, W), natural_h(a).min(room))
}

/// Top of the part that scrolls (under the header), px at `scale`.
fn body_top(scale: f32) -> i32 {
    ((PAD + HEADER + GAP / 2.0) * scale).round() as i32
}

/// Tallest the window may be next to the strip it opens from.
fn max_h(a: &App) -> Option<i32> {
    let (anchor, tb, _) = a.anchor()?;
    let center = POINT { x: (anchor.l + anchor.r) / 2, y: (anchor.t + anchor.b) / 2 };
    let work = crate::taskbar::monitor_info(unsafe { MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST) }).map_or(tb.work, |m| m.1);
    let docked = a.s.mode != crate::settings::Mode::Float;
    Some(tallest(work, anchor, docked.then_some(tb.edge), sc(a, 10.0), TASKBAR_GAP, sc(a, 320.0)))
}

/// Room for the window in the work area: `g` px from the screen's edges, `tg` from the taskbar it
/// is docked to (`edge`; None = a floating widget), never over the strip it opens from. `least` is
/// the height below which a floating widget's window goes beside it instead.
fn tallest(work: Rect, anchor: Rect, edge: Option<Edge>, g: i32, tg: i32, least: i32) -> i32 {
    let whole = work.h() - 2 * g;
    let h = match edge {
        // The strip can reach past the work area (an auto-hidden taskbar keeps no room).
        Some(Edge::Bottom) => work.b.min(anchor.t) - tg - (work.t + g),
        Some(Edge::Top) => (work.b - g) - (work.t.max(anchor.b) + tg),
        Some(Edge::Left | Edge::Right) => whole,
        None => {
            let beside = (anchor.t - tg - (work.t + g)).max((work.b - g) - (anchor.b + tg));
            if beside >= least {
                beside
            } else {
                whole
            }
        }
    };
    // Some odd monitor set-up: still a window, inside the screen.
    if h < 160 {
        whole.max(160)
    } else {
        h
    }
}

/// Lay the picked items out again (a sample came, something was picked or taken out).
/// `feed`: take the sample the app just made.
pub fn update(a: &mut App, feed: bool) {
    if a.m.s.hover_more.is_empty() {
        a.popup_board = None;
        return;
    }
    let fresh = a.popup_board.is_none();
    let mut b = a.popup_board.take().unwrap_or_default();
    if feed || fresh {
        b.feed(a);
    }
    let dpi = (scale(a) * 96.0).round() as u32;
    b.layout(&a.m.s.hover_more, dpi, sc(a, W) - 2 * sc(a, PAD));
    a.popup_board = Some(b);
}

pub fn reposition(a: &mut App) {
    update(a, false);
    let (w, h) = size(a);
    let max = natural_h(a) - h;
    a.popup_scroll.set_max(max);
    let Some((x, y)) = place(a, w, h) else {
        return;
    };
    unsafe {
        SetWindowPos(a.popup, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE);
        InvalidateRect(a.popup, std::ptr::null(), 0);
    }
}

/// Where a `w`×`h` box goes next to the taskbar strip: the hover popup's spot.
/// The update window uses it too, so both sit in the same place.
pub fn place(a: &App, w: i32, h: i32) -> Option<(i32, i32)> {
    place_gap(a, w, h, TASKBAR_GAP)
}

/// `place` with `tg` px between the box and the taskbar strip it sits next to. The incident flyout
/// and the 2.32 looks' unlock toast use 12 px (`flyout::GAP`), the details popup 5.
pub fn place_gap(a: &App, w: i32, h: i32, tg: i32) -> Option<(i32, i32)> {
    let (anchor, tb, _) = a.anchor()?;
    let g = sc(a, 10.0);
    // Taskbar side: a fixed gap at every DPI (the 100% look), so the box
    // sits close to the strip it opened from.
    let center = POINT { x: (anchor.l + anchor.r) / 2, y: (anchor.t + anchor.b) / 2 };
    let work = crate::taskbar::monitor_info(unsafe { MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST) })
        .map_or(tb.work, |m| m.1);
    let above = (anchor.r - w, anchor.t - h - tg);
    let below = (anchor.r - w, anchor.b + tg);
    let left = (anchor.l - w - tg, anchor.b - h);
    let right = (anchor.r + tg, anchor.b - h);
    // Preferred side first (away from the taskbar), then any side that fits.
    let order = match (a.s.mode, tb.edge) {
        (crate::settings::Mode::Float, _) | (_, Edge::Bottom) => [above, below, left, right],
        (_, Edge::Top) => [below, above, left, right],
        (_, Edge::Left) => [right, above, below, left],
        (_, Edge::Right) => [left, above, below, right],
    };
    // Screen edges keep the full margin; the edge the taskbar sits on gets the half one.
    let docked = a.s.mode != crate::settings::Mode::Float;
    let m = |e: Edge| if docked && tb.edge == e { tg } else { g };
    let clamp = |(x, y): (i32, i32)| {
        (
            fit(x, work.l + m(Edge::Left), work.r - w - m(Edge::Right)),
            fit(y, work.t + m(Edge::Top), work.b - h - m(Edge::Bottom)),
        )
    };
    let clear = |(x, y): (i32, i32)| !(x < anchor.r && x + w > anchor.l && y < anchor.b && y + h > anchor.t);
    Some(order.iter().map(|p| clamp(*p)).find(|p| clear(*p)).unwrap_or_else(|| clamp(order[0])))
}

pub fn show(a: &mut App, pinned: bool) {
    if a.popup.is_null() {
        return;
    }
    a.popup_pinned = pinned;
    a.popup_acrylic = style_popup(a.popup, a.dark);
    a.popup_dark = a.dark;
    a.popup_scroll.reset();
    a.popup_drag = None;
    if a.s.hover(crate::settings::HOVER_USAGE) {
        crate::appuse::refresh(std::time::Duration::from_secs(900));
    }
    reposition(a);
    unsafe { ShowWindow(a.popup, SW_SHOWNOACTIVATE) };
}

pub fn hide(a: &mut App) {
    a.popup_pinned = false;
    a.popup_hover = None;
    a.popup_tracking = false;
    if a.popup_drag.take().is_some() {
        unsafe { ReleaseCapture() };
    }
    crate::vsync::stop(crate::vsync::Clock::Popup);
    a.popup_scrolling = false;
    if !a.popup.is_null() {
        unsafe { ShowWindow(a.popup, SW_HIDE) };
    }
}

// ================================================================ drawing

/// Everything the drawing helpers read.
struct Env<'a> {
    a: &'a App,
    f: &'a Fonts,
    /// Palette used for painting (translucent with the acrylic backdrop).
    pal: Pal,
    /// Opaque palette (tooltips, markers).
    base: Pal,
    scale: f32,
    hover: Option<(i32, i32)>,
    /// Where the scrolling part starts: what slid under the header is not under the pointer.
    body_t: i32,
    /// Corner factor of small shapes (1 = the old rounding; the 2.32 looks scale it with their card radius).
    rk: f32,
    /// Chart window in samples.
    n: usize,
}

impl Env<'_> {
    fn sc(&self, v: f32) -> i32 {
        (v * self.scale).round() as i32
    }
    fn hot(&self, r: Rect) -> bool {
        self.hover.is_some_and(|(x, y)| r.contains(x, y) && (y >= self.body_t) == (r.b > self.body_t))
    }
}

#[derive(Default)]
struct Out {
    hits: Vec<(Rect, PopupHit)>,
    tip: Option<Tip>,
}

struct Tip {
    /// Marker column and the chart's hit rect.
    x: i32,
    r: Rect,
    text: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// 0..100 %, averaged when downsampled.
    Pct,
    /// Network rate, peak per bucket so spikes stay visible.
    Net,
    /// Disk rate, peak per bucket.
    Disk,
}

struct Trace {
    m: Metric,
    col: Rgba,
    tag: &'static str,
}

/// Last `n` samples of `h` reduced to at most `cols` points (NaN = no data
/// yet). Point `k` of `m` covers window samples [k*n/m, (k+1)*n/m).
fn reduce(h: &VecDeque<f32>, n: usize, cols: usize, peak: bool) -> Vec<f32> {
    let len = h.len();
    let m = cols.min(n).max(1);
    (0..m)
        .map(|k| {
            let lo = k * n / m;
            let hi = ((k + 1) * n / m).max(lo + 1);
            let (mut sum, mut cnt, mut mx) = (0.0f32, 0u32, f32::MIN);
            for w in lo..hi {
                let Some(i) = (len + w).checked_sub(n) else {
                    continue;
                };
                let v = h[i];
                sum += v;
                cnt += 1;
                mx = mx.max(v);
            }
            match (cnt, peak) {
                (0, _) => f32::NAN,
                (_, true) => mx,
                (c, false) => sum / c as f32,
            }
        })
        .collect()
}

fn ago_text(secs: f32) -> String {
    let s = secs.max(0.0).round() as u64;
    match s {
        0 => "now".into(),
        1..=59 => format!("{} s ago", s),
        60..=599 => format!("{} min {} s ago", s / 60, s % 60),
        _ => format!("{} min ago", s / 60),
    }
}

fn kind_text(e: &Env, k: Kind, v: f32) -> String {
    match k {
        Kind::Pct => format!("{:.0}%", v),
        Kind::Net => fmt::speed(v as f64, e.a.s.unit),
        Kind::Disk => fmt::rate(v as f64),
    }
}

/// Draws one chart (one or more traces sharing a scale), registers its hover
/// region and, while the mouse is over it, the marker and tooltip.
/// With `mirror`, the first trace grows up from a centre line and the second
/// hangs below it (download / upload, read / write).
#[allow(clippy::too_many_arguments)]
fn chart(c: &mut Canvas, e: &Env, out: &mut Out, r: Rect, kind: Kind, traces: &[Trace], mirror: bool) {
    if r.is_empty() || traces.is_empty() {
        return;
    }
    let rw = r.w() as usize;
    let peak = kind != Kind::Pct;
    let raws: Vec<Vec<f32>> = traces.iter().map(|t| reduce(&e.a.hist[t.m.idx()], e.n, rw, peak)).collect();
    let m = raws[0].len();
    let top = match kind {
        Kind::Pct => 100.0,
        Kind::Net => raws.iter().flatten().copied().filter(|v| !v.is_nan()).fold(64.0 * 1024.0, f32::max),
        Kind::Disk => raws.iter().flatten().copied().filter(|v| !v.is_nan()).fold(1024.0 * 1024.0, f32::max),
    };
    // Each trace's area and direction (down = hangs from its top edge).
    let mid = r.t + r.h() * 56 / 100;
    let area = |i: usize| -> (Rect, bool) {
        match (mirror, i) {
            (false, _) => (r, false),
            (true, 0) => (Rect { b: mid, ..r }, false),
            (true, _) => (Rect { t: mid + 1, ..r }, true),
        }
    };
    if mirror {
        c.fill_rect(Rect { t: mid, b: mid + 1, ..r }, e.pal.track);
    }
    for (i, (t, raw)) in traces.iter().zip(&raws).enumerate() {
        let norm: Vec<f32> = raw.iter().map(|v| if v.is_nan() { 0.0 } else { v / top }).collect();
        let (ar, down) = area(i);
        c.spark_dir(ar, &norm, t.col, down);
    }
    let hit = Rect { t: r.t - e.sc(4.0), b: r.b + e.sc(4.0), ..r };
    out.hits.push((hit, PopupHit::Chart));
    let Some((hx, _)) = e.hover else { return };
    if !e.hot(hit) || raws.iter().all(|v| v.iter().all(|x| x.is_nan())) {
        return;
    }
    // Nearest point to the mouse, and the column the chart draws it in.
    let span = (rw as f32 - 1.0).max(1.0);
    let k = ((((hx - r.l) as f32) / span).clamp(0.0, 1.0) * (m as f32 - 1.0)).round() as usize;
    let k = k.min(m - 1);
    let colx = r.l + (k as f32 * span / (m as f32 - 1.0).max(1.0)).round() as i32;
    if raws.iter().all(|v| v[k].is_nan()) {
        return;
    }
    c.fill_rect(Rect { l: colx, t: r.t, r: colx + (e.scale.round() as i32).max(1), b: r.b }, e.base.fg.with_a(110));
    let d = e.sc(3.0);
    let mut parts = Vec::new();
    for (i, (t, raw)) in traces.iter().zip(&raws).enumerate() {
        let v = raw[k];
        if v.is_nan() {
            continue;
        }
        let (ar, down) = area(i);
        let off = ((v / top).clamp(0.0, 1.0) * ar.h() as f32).round() as i32;
        let y = if down { ar.t + off } else { ar.b - off };
        c.fill_round(Rect { l: colx - d - 1, t: y - d - 1, r: colx + d + 2, b: y + d + 2 }, d as f32 + 1.5, e.base.card);
        c.fill_round(Rect { l: colx - d, t: y - d, r: colx + d + 1, b: y + d + 1 }, d as f32 + 0.5, t.col);
        let val = kind_text(e, kind, v);
        parts.push(if t.tag.is_empty() { val } else { format!("{} {}", t.tag, val) });
    }
    let n = e.n as f32;
    let center = (k as f32 + 0.5) * n / m as f32 - 0.5;
    let secs = (n - 1.0 - center) * e.a.s.interval_ms as f32 / 1000.0;
    out.tip = Some(Tip { x: colx, r: hit, text: format!("{} \u{00B7} {}", parts.join("   "), ago_text(secs)) });
}

fn draw_tip(c: &mut Canvas, e: &Env, t: &Tip) {
    let font = e.f.small;
    let (tw, th) = c.measure(font, &t.text);
    let (px, py) = (e.sc(8.0), e.sc(5.0));
    let (w, h) = (tw + 2 * px, th + 2 * py);
    let edge = e.sc(4.0);
    let x = fit(t.x - w / 2, edge, c.w - w - edge);
    let mut y = t.r.t - h - e.sc(6.0);
    if y < edge {
        y = t.r.b + e.sc(6.0);
    }
    let r = Rect { l: x, t: y, r: x + w, b: y + h };
    c.fill_round(r, 6.0 * e.scale * e.rk, e.base.chip);
    c.stroke_round(r, 6.0 * e.scale * e.rk, e.base.dim.with_a(120));
    c.text(font, &t.text, x + px, y + py, e.base.fg);
}

/// Card with hairline border (brighter while hovered).
fn card(c: &mut Canvas, r: Rect, rad: f32, pal: &Pal, hot: bool, scale: f32) {
    c.fill_round(Rect { l: r.l + 1, t: r.t + 1, r: r.r - 1, b: r.b - 1 }, rad - 1.0, pal.card);
    c.stroke_round(r, rad, if hot { pal.border.mix(pal.dim, 0.55) } else { pal.border });
    let tk = crate::look::live();
    if tk.look.is_new() {
        let ctx = crate::looks::DecorCtx { zone: crate::looks::Zone::Card, rect: r, tk: &tk, scale, t: 0.0, reduced: true };
        crate::looks::decor(c, tk.look, &ctx);
    }
}

/// A chip, segmented control or segment in a 2.32 look's own style (`looks::chip`); the ink of a label on
/// it, or None for the original three looks (the caller draws its pill).
fn look_chip(c: &mut Canvas, tk: &crate::look::Tokens, scale: f32, r: Rect, selected: bool, hover: bool) -> Option<Rgba> {
    if !tk.look.is_new() {
        return None;
    }
    crate::looks::chip(c, tk.look, &crate::looks::ChipPaint { rect: r, selected, hover, scale, tk })
}

/// Pill-shaped chip right-aligned at `*x`, if it still fits right of `min_x`.
#[allow(clippy::too_many_arguments)]
fn chip(c: &mut Canvas, f: HFONT, text: &str, x: &mut i32, min_x: i32, y: i32, h: i32, gap: i32, pal: &Pal, lk: (&crate::look::Tokens, f32)) {
    let (tw, th) = c.measure(f, text);
    let w = tw + h;
    if *x - w < min_x {
        return;
    }
    let r = Rect { l: *x - w, t: y, r: *x, b: y + h };
    if look_chip(c, lk.0, lk.1, r, false, false).is_none() {
        c.fill_round(r, h as f32 / 2.0, pal.chip);
    }
    c.text(f, text, r.l + h / 2, y + (h - th) / 2, pal.dim);
    *x -= w + gap;
}

thread_local! {
    /// The next paint differs from the last one by the scroll offset alone.
    static SCROLL_ONLY: Cell<bool> = const { Cell::new(false) };
    /// The frame on screen has a chart's tooltip over it.
    static TIP_ON: Cell<bool> = const { Cell::new(false) };
}

/// Scroll bar of the window: track (its hit area) and thumb, when there is more than fits.
fn scrollbar(a: &App, w: i32, h: i32, scale: f32, wide: bool) -> Option<(Rect, Rect)> {
    let sc = |v: f32| (v * scale).round() as i32;
    if a.popup_scroll.max <= 0 {
        return None;
    }
    let track = Rect { l: w - sc(PAD), t: body_top(scale) + sc(4.0), r: w, b: h - sc(8.0) };
    // The bar shows the scrolling part's share: the header does not scroll.
    let view = h - body_top(scale);
    let (t, th) = crate::scroll::thumb(track.h(), view, view + a.popup_scroll.max, a.popup_scroll.pos, sc(28.0));
    let bw = sc(if wide { 6.0 } else { 4.0 });
    let l = track.l + (track.w() - bw) / 2;
    Some((track, Rect { l, t: track.t + t, r: l + bw, b: track.t + t + th }))
}

fn paint(a: &mut App, hwnd: HWND) {
    // Size can change (GPU appears, cap set…): keep window in sync.
    let (w, h) = size(a);
    let scroll_only = SCROLL_ONLY.with(|f| f.replace(false));
    if let Some(r) = window_rect(hwnd) {
        if r.w() != w || r.h() != h {
            reposition(a);
        }
    }
    let max = natural_h(a) - size(a).1;
    a.popup_scroll.set_max(max);
    // Theme switched while open: restyle the backdrop (acrylic tint, frame).
    if a.popup_dark != a.dark {
        a.popup_acrylic = style_popup(hwnd, a.dark);
        a.popup_dark = a.dark;
    }
    let scale = scale(a);
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let dc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(hwnd, &mut rc) };
    let (cw, ch) = (rc.right.max(1), rc.bottom.max(1));

    // Fonts and canvas are cached across the once-per-second repaints.
    let mut cache = a.popup_cache.take().filter(|(f, _)| f.scale == scale && f.look == crate::look::current());
    let (f, mut c) = cache.take().unwrap_or_else(|| (Fonts::gray(scale), Canvas::new()));
    let same = c.w == cw && c.h == ch;
    c.resize(cw, ch);
    let body = Rect { l: 0, t: body_top(scale), r: cw, b: ch };
    let now = a.popup_scroll.px();
    let d = now - a.popup_drawn;
    let mut board = a.popup_board.take();
    // While it scrolls nothing is under the pointer: a highlight or a tip would be dragged along.
    let hover = a.popup_hover;
    if a.popup_scrolling {
        a.popup_hover = None;
    }
    if scroll_only && same && !TIP_ON.with(Cell::get) && d.abs() < body.h() / 2 && crate::looks::scroll_shift(crate::look::current()) {
        // Only the scroll moved since the last frame: move the pixels, draw the strip that came in.
        let _p = crate::perf::span("popup_scroll");
        if d != 0 {
            c.shift_rows(body, -d);
            let strip = if d > 0 { Rect { t: body.b - d, ..body } } else { Rect { b: body.t - d, ..body } };
            // The scroll bar sits in the right margin: redraw that column too.
            let bar = Rect { l: cw - (PAD * scale).round() as i32, ..body };
            for lim in [strip, bar] {
                c.set_limit(Some(lim));
                let mut out = Out::default();
                draw(a, &mut c, &f, scale, &mut out, board.as_deref_mut(), Some(lim));
            }
            c.set_limit(None);
            for (r, _) in a.popup_hits.iter_mut().filter(|x| x.0.b > body.t) {
                r.t -= d;
                r.b -= d;
            }
        }
    } else {
        let mut out = Out { hits: std::mem::take(&mut a.popup_hits), tip: None };
        out.hits.clear();
        draw(a, &mut c, &f, scale, &mut out, board.as_deref_mut(), None);
        a.popup_hits = out.hits;
    }
    a.popup_hover = hover;
    a.popup_board = board;
    a.popup_drawn = now;
    c.blit(dc, 0, 0);
    a.popup_cache = Some((f, c));
    unsafe { EndPaint(hwnd, &ps) };
}

/// Avatar colour for a process name: stable hue from the name, soft pastel.
pub(crate) fn avatar_col(name: &str) -> Rgba {
    let h = name.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) % 360;
    // hsl(h, 55%, 68%)
    let (s, l) = (0.55f32, 0.68f32);
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h as f32 / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    let u = |v: f32| ((v + m) * 255.0).round() as u8;
    Rgba::rgb(u(r), u(g), u(b))
}

/// 240° dial track plus the value arc (`frac` 0..1).
#[allow(clippy::too_many_arguments)]
pub(crate) fn dial(c: &mut Canvas, cx: f32, cy: f32, r: f32, thick: f32, frac: f32, col: Rgba, track: Rgba) {
    // The 2.32 looks draw it as their own ring (HUD's ticks, Lime's dots, Flash's slits...), full circle.
    if crate::look::current().is_new() {
        c.ring(cx, cy, r + thick / 2.0, thick, 1.0, track);
        c.ring(cx, cy, r + thick / 2.0, thick, frac.clamp(0.0, 1.0), col);
        return;
    }
    c.stroke_arc(cx, cy, r, thick, DIAL_A0, DIAL_A0 + DIAL_SPAN, track);
    let f = frac.clamp(0.0, 1.0);
    if f > 0.004 {
        c.stroke_arc(cx, cy, r, thick, DIAL_A0, DIAL_A0 + DIAL_SPAN * f, col);
    }
}

/// Network rate on a log scale, 1 KB/s (empty) to 1 GB/s (full).
/// "28.4 / 63.6 GB": the unit once when both sides share it, so it fits a
/// narrow gauge card.
fn used_of(used: u64, total: u64) -> String {
    let (u, t) = (fmt::bytes(used), fmt::bytes(total));
    match (u.rsplit_once(' '), t.rsplit_once(' ')) {
        (Some((un, uu)), Some((_, tu))) if uu == tu => format!("{un} / {t}"),
        _ => format!("{u} / {t}"),
    }
}

pub(crate) fn log_frac(bytes_per_s: f64) -> f32 {
    ((bytes_per_s.max(1024.0) / 1024.0).log10() / 6.0).clamp(0.0, 1.0) as f32
}

/// "64.2 KB/s" → ("64.2", "KB/s").
fn split_unit(s: &str) -> (String, String) {
    match s.rsplit_once(' ') {
        Some((n, u)) => (n.to_string(), u.to_string()),
        None => (s.to_string(), String::new()),
    }
}

/// One "▼ 64.2 KB/s" line of a dial card: marker, value, small unit, all
/// within `max_w` (the number steps down a size when the look's face runs wide).
#[allow(clippy::too_many_arguments)]
fn value_row(c: &mut Canvas, f: &Fonts, x: i32, y: i32, max_w: i32, mark: &str, text: &str, big: bool, col: Rgba, dim: Rgba, scale: f32) {
    let sc = |v: f32| (v * scale).round() as i32;
    let (n, u) = split_unit(text);
    let nx = x + sc(12.0).max(c.measure(f.caps, mark).0 + sc(4.0));
    let room = x + max_w - nx - sc(4.0) - c.measure(f.small, &u).0;
    let fonts = if big { [f.mid, f.bold, f.small] } else { [f.bold, f.small, f.small] };
    let (font, n) = c.fit_text(&fonts, &n, room);
    let (_, nh) = c.measure(font, &n);
    let (_, mh) = c.measure(f.caps, mark);
    c.text(f.caps, mark, x, y + nh - mh - sc(1.0), col);
    let nw = c.measure(font, &n).0;
    c.text(font, &n, nx, y, col);
    let (_, uh) = c.measure(f.small, &u);
    c.text(f.small, &u, nx + nw + sc(4.0), y + nh - uh - sc(1.0), dim);
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// Draw the window; with `lim`, only what meets that strip of the scrolling part.
fn draw(a: &App, c: &mut Canvas, f: &Fonts, scale: f32, out: &mut Out, board: Option<&mut crate::monitor::hover::Board>, lim: Option<Rect>) {
    let sc = |v: f32| (v * scale).round() as i32;
    let base = palette(a.dark);
    let tk = crate::look::tokens(a.dark);
    let pal = if a.popup_acrylic { translucent(palette(a.dark), a.dark) } else { palette(a.dark) };
    let ms = a.s.interval_ms.max(1) as usize;
    let rk = if tk.look.is_new() { crate::looks::popup_style(tk.look).radius.map_or(1.0, |r| r as f32 / 10.0) } else { 1.0 };
    let e = Env { a, f, pal, base, scale, hover: a.popup_hover, body_t: body_top(scale), rk, n: (a.popup_range * 1000 / ms).clamp(2, HIST) };
    let pal = &e.pal;
    let pad = sc(PAD);
    let rad = if tk.look.is_new() { crate::looks::popup_style(tk.look).radius.map_or(10.0, |r| r as f32) * scale } else { 10.0 * scale };
    c.clear(pal.bg);
    if tk.look.is_new() {
        let ctx = crate::looks::DecorCtx { zone: crate::looks::Zone::Popup, rect: Rect { l: 0, t: 0, r: c.w, b: c.h }, tk: &tk, scale, t: 0.0, reduced: true };
        crate::looks::decor(c, tk.look, &ctx);
    }

    // Under the header everything scrolls.
    let chip_h = sc(22.0);
    let body = Rect { l: 0, t: e.body_t, r: c.w, b: c.h };
    if lim.is_none() {
        header(a, c, f, scale, out, &e, &tk);
    }
    let head_hits = out.hits.len();
    c.set_clip(Some(body));
    // The scroll bar's column (the right margin) has no cards in it.
    if lim.is_none_or(|l| l.l < c.w - pad) {
        draw_body(a, c, f, scale, out, &e, &tk, rad, chip_h, board, lim.unwrap_or(body));
    }
    c.set_clip(None);
    // Regions that slid under the header are not there to click.
    for (r, _) in &mut out.hits[head_hits..] {
        r.t = r.t.max(body.t);
        r.b = r.b.max(r.t);
    }
    if let Some((_, thumb)) = scrollbar(a, c.w, c.h, scale, a.popup_drag.is_some() || a.popup_hover.is_some_and(|(x, y)| x >= c.w - pad && y >= body.t)) {
        c.fill_round(thumb, thumb.w() as f32 / 2.0, pal.dim.with_a(if a.popup_drag.is_some() { 230 } else { 150 }));
    }
    let tip = out.tip.take();
    if lim.is_none() {
        TIP_ON.with(|f| f.set(tip.is_some()));
    }
    if let Some(t) = tip {
        draw_tip(c, &e, &t);
    }
}

/// Logo + name, range control, uptime (clock icon), battery.
fn header(a: &App, c: &mut Canvas, f: &Fonts, scale: f32, out: &mut Out, e: &Env, tk: &crate::look::Tokens) {
    let sc = |v: f32| (v * scale).round() as i32;
    let pal = &e.pal;
    let s = &a.snap;
    let pad = sc(PAD);
    let right = c.w - pad;
    // Two lines beside the logo: "Resource Monitor" over "by Emulsion Labs".
    let chip_h = sc(22.0);
    let logo = sc(HEADER);
    crate::logo::draw(c, pad, pad, logo, a.dark, None);
    let name_x = pad + logo + sc(9.0);
    let (name_w, name_h) = c.measure(f.bold, "Resource Monitor");
    let (by_w, by_h) = c.measure(f.small, "by Emulsion Labs");
    let top = pad + (logo - name_h - by_h) / 2;
    c.text(f.bold, "Resource Monitor", name_x, top, pal.fg);
    c.text(f.small, "by Emulsion Labs", name_x, top + name_h, pal.dim);
    let min_x = name_x + name_w.max(by_w) + sc(14.0);
    // A click on the logo and name opens the Monitor page.
    out.hits.push((Rect { l: pad, t: pad, r: min_x - sc(4.0), b: pad + logo }, PopupHit::Monitor));
    // The chips sit on the logo's centre line.
    let y = pad + (logo - chip_h) / 2;
    let mut x = right;
    {
        // Segmented time-range control.
        let widths: Vec<i32> = RANGES.iter().map(|(t, _)| c.measure(f.small, t).0 + sc(16.0)).collect();
        let total = widths.iter().sum::<i32>() + sc(4.0);
        let r = Rect { l: x - total, t: y, r: x, b: y + chip_h };
        if look_chip(c, tk, scale, r, false, false).is_none() {
            c.fill_round(r, chip_h as f32 / 2.0, pal.chip);
        }
        let mut sx = r.l + sc(2.0);
        for ((label, secs), w) in RANGES.iter().zip(&widths) {
            let seg = Rect { l: sx, t: y + sc(2.0), r: sx + w, b: y + chip_h - sc(2.0) };
            let on = a.popup_range == *secs;
            let mut sel_ink = None;
            if on {
                sel_ink = look_chip(c, tk, scale, seg, true, e.hot(seg));
                if sel_ink.is_none() {
                    c.fill_round(seg, seg.h() as f32 / 2.0, pal.fg.with_a(if a.dark { 46 } else { 34 }));
                }
            }
            let (tw, th) = c.measure(f.small, label);
            let col = sel_ink.unwrap_or(if on || e.hot(seg) { pal.fg } else { pal.dim });
            c.text(f.small, label, seg.l + (seg.w() - tw) / 2, seg.t + (seg.h() - th) / 2, col);
            out.hits.push((seg, PopupHit::Range(*secs)));
            sx += w;
        }
        x = r.l - sc(6.0);
    }
    {
        // Gauges | Icons: a ring and a chip, one segment each.
        let segw = chip_h + sc(4.0);
        let r = Rect { l: x - segw * 2 - sc(4.0), t: y, r: x, b: y + chip_h };
        if r.l >= min_x {
            if look_chip(c, tk, scale, r, false, false).is_none() {
                c.fill_round(r, chip_h as f32 / 2.0, pal.chip);
            }
            for (i, on) in [false, true].into_iter().enumerate() {
                let seg = Rect { l: r.l + sc(2.0) + i as i32 * segw, t: y + sc(2.0), r: r.l + sc(2.0) + (i as i32 + 1) * segw, b: y + chip_h - sc(2.0) };
                let sel = a.s.tile_icons == on;
                let mut sel_ink = None;
                if sel {
                    sel_ink = look_chip(c, tk, scale, seg, true, e.hot(seg));
                    if sel_ink.is_none() {
                        c.fill_round(seg, seg.h() as f32 / 2.0, pal.fg.with_a(if a.dark { 46 } else { 34 }));
                    }
                }
                let col = sel_ink.unwrap_or(if sel || e.hot(seg) { pal.fg } else { pal.dim });
                let (cx, cy) = ((seg.l + seg.r) as f32 / 2.0, (seg.t + seg.b) as f32 / 2.0);
                if on {
                    let h = 4.5 * scale;
                    c.stroke_round(Rect { l: (cx - h) as i32, t: (cy - h) as i32, r: (cx + h) as i32, b: (cy + h) as i32 }, 1.5 * scale, col);
                    let q = 1.6 * scale;
                    for (dx, dy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0)] {
                        let (qx, qy) = (cx + dx * 1.6 * scale, cy + dy * 1.6 * scale);
                        c.fill_rect(Rect { l: (qx - q / 2.0) as i32, t: (qy - q / 2.0) as i32, r: (qx + q / 2.0).ceil() as i32, b: (qy + q / 2.0).ceil() as i32 }, col);
                    }
                } else {
                    c.stroke_arc(cx, cy, 4.6 * scale, 1.6 * scale, 0.0, std::f32::consts::TAU, col.with_a(90));
                    c.stroke_arc(cx, cy, 4.6 * scale, 1.6 * scale, -std::f32::consts::FRAC_PI_2, 0.6, col);
                }
                out.hits.push((seg, PopupHit::TileStyle(on)));
            }
            x = r.l - sc(6.0);
        }
    }
    {
        // Uptime chip: clock icon + "2d 3h".
        let t = fmt::duration(s.uptime_secs);
        let (tw, th) = c.measure(f.small, &t);
        let icon = sc(12.0);
        let w = tw + icon + sc(5.0) + chip_h;
        if x - w >= min_x {
            let r = Rect { l: x - w, t: y, r: x, b: y + chip_h };
            if look_chip(c, tk, scale, r, false, false).is_none() {
                c.fill_round(r, chip_h as f32 / 2.0, pal.chip);
            }
            let (icx, icy) = ((r.l + chip_h / 2) as f32 + icon as f32 / 2.0, (y + chip_h / 2) as f32);
            let ir = 4.8 * scale;
            c.stroke_arc(icx, icy, ir, 1.3 * scale, 0.0, std::f32::consts::TAU, pal.dim);
            let lw = (1.3 * scale).round().max(1.0) as i32;
            let (hx, hy) = (icx.round() as i32, icy.round() as i32);
            c.fill_rect(Rect { l: hx - lw / 2, t: hy - sc(3.0), r: hx - lw / 2 + lw, b: hy + 1 }, pal.dim);
            c.fill_rect(Rect { l: hx - lw / 2, t: hy - lw / 2, r: hx + sc(2.5), b: hy - lw / 2 + lw }, pal.dim);
            c.text(f.small, &t, r.l + chip_h / 2 + icon + sc(5.0), y + (chip_h - th) / 2, pal.dim);
            x -= w + sc(6.0);
        }
    }
    if let (Some(b), true) = (s.battery, a.s.hover(crate::settings::HOVER_BAT)) {
        let mut t = format!("Battery {}%", b.percent);
        if b.charging {
            t.push_str(" \u{2191}");
        } else if let (Some(sec), false) = (b.secs_left, b.on_ac) {
            t.push_str(&format!(" \u{00B7} {}", fmt::duration(sec as u64)));
        }
        chip(c, f.small, &t, &mut x, min_x, y, chip_h, sc(6.0), pal, (tk, scale));
    }
}

/// The cards under the header, scrolled; only those that meet `lim`.
#[allow(clippy::too_many_arguments)]
fn draw_body(a: &App, c: &mut Canvas, f: &Fonts, scale: f32, out: &mut Out, e: &Env, tk: &crate::look::Tokens, rad: f32, chip_h: i32, board: Option<&mut crate::monitor::hover::Board>, lim: Rect) {
    let sc = |v: f32| (v * scale).round() as i32;
    // Metric colours drawn as text go through `legible` (a custom metric colour can be anything).
    let ink = |col: Rgba| tk.legible(col, tk.panel);
    let pal = &e.pal;
    let s = &a.snap;
    let pad = sc(PAD);
    let gap = sc(GAP);
    let right = c.w - pad;
    let vis = |t: i32, h: i32| t + h > lim.t && t < lim.b;
    let mut y = pad + sc(HEADER) + gap - a.popup_scroll.px();

    // ---- ring gauges: ring, label, one short line, sparkline
    struct Gauge {
        label: &'static str,
        pct: f32,
        sub: String,
        sub_col: Rgba,
        m: Metric,
        hit: PopupHit,
    }
    let mut gauges = vec![
        Gauge {
            label: "CPU",
            pct: s.cpu,
            sub: s.top_cpu.first().map_or(String::new(), |p| format!("{} {:.0}%", p.name, p.cpu)),
            sub_col: pal.dim,
            m: Metric::Cpu,
            hit: PopupHit::TaskMgr,
        },
        Gauge {
            label: "MEMORY",
            pct: s.ram_pct,
            sub: used_of(s.ram_used, s.ram_total),
            sub_col: pal.dim,
            m: Metric::Ram,
            hit: PopupHit::TaskMgr,
        },
    ];
    if let Some(g) = s.gpu {
        // Temperature if known (tinted when hot), else VRAM in use.
        let (sub, sub_col) = match s.gpu_temp {
            Some(t) => (
                format!("{:.0} \u{00B0}C", t),
                a.pct_of(Metric::GpuTemp).map_or(pal.dim, |p| a.heat_text(pal.dim, p)),
            ),
            None => (s.vram_used.map_or(String::new(), |v| format!("{} VRAM", fmt::bytes(v))), pal.dim),
        };
        gauges.push(Gauge { label: "GPU", pct: g, sub, sub_col, m: Metric::Gpu, hit: PopupHit::TaskMgr });
    } else if let Some(d) = s.disk_active {
        gauges.push(Gauge {
            label: "DISK",
            pct: d,
            sub: "active time".into(),
            sub_col: pal.dim,
            m: Metric::DiskActive,
            hit: PopupHit::ResMon,
        });
    }
    // Only what the Monitor page's "show in hover" buttons picked.
    gauges.retain(|g| gauge_shown(a, g.m));
    let icons = a.s.tile_icons;
    let pk = crate::liticon::resolve([a.s.icon_mem, a.s.icon_gpu, a.s.icon_disk, a.s.icon_eth, a.s.icon_wifi, a.s.icon_net], crate::liticon::detect(a.detail(), s));
    let an = crate::liticon::Anim::default();
    let live = crate::liticon::Live { warn: a.s.warn_pct, crit: a.s.crit_pct, ..Default::default() };
    let n = (gauges.len() as i32).max(1);
    let gw = (right - pad - gap * (n - 1)) / n;
    let gh = if gauges.is_empty() { -gap } else { sc(RINGS) };
    for (i, g) in gauges.iter().enumerate().filter(|_| vis(y, gh)) {
        let x = pad + i as i32 * (gw + gap);
        let r = Rect { l: x, t: y, r: x + gw, b: y + gh };
        card(c, r, rad, pal, e.hot(r), scale);
        out.hits.push((r, g.hit));
        let acc = accent(g.m, a.dark);
        let col = a.heat(acc, g.pct);
        let (cx, cy) = ((x + gw / 2) as f32, (y + sc(44.0)) as f32);
        let v = format!("{:.0}%", g.pct);
        let (_, vh) = c.measure(f.mid, &v);
        if icons {
            // The part's drawing, the number under it (never on it).
            let glyph = match g.m {
                Metric::Cpu => crate::liticon::Glyph::Cpu,
                Metric::Ram => pk.mem,
                Metric::Gpu => pk.gpu,
                _ => pk.disk,
            };
            let size = (54.0 * scale).min((gw - sc(16.0)) as f32);
            let lv = crate::liticon::Live { v: g.pct, cores: &a.detail().core_pct, ..live };
            crate::liticon::draw(c, glyph, cx - size / 2.0, (y + sc(6.0)) as f32, size, &lv, &an, tk);
            c.numeral_center(f.mid, &v, cx as i32, y + sc(68.0) - vh / 2, a.heat_text(pal.fg, g.pct));
        } else {
            let rr = 34.0 * scale;
            let th = 6.5 * scale;
            c.ring(cx, cy, rr, th, 1.0, pal.track);
            c.ring(cx, cy, rr, th, g.pct / 100.0, col);
            c.numeral_center(f.mid, &v, cx as i32, cy as i32 - vh / 2, a.heat_text(pal.fg, g.pct));
        }
        c.text_center(f.caps, g.label, cx as i32, y + sc(85.0), pal.dim);
        let sub = c.ellipsize(f.small, &g.sub, gw - sc(16.0));
        c.text_center(f.small, &sub, cx as i32, y + sc(99.0), g.sub_col);
        let cr = Rect { l: x + sc(12.0), t: y + sc(118.0), r: x + gw - sc(12.0), b: y + gh - sc(9.0) };
        chart(c, e, out, cr, Kind::Pct, &[Trace { m: g.m, col: acc, tag: "" }], false);
    }
    y += gh + gap;

    // Shared geometry of the two dial cards.
    let dial_d = sc(72.0);
    let vals_x = pad + sc(10.0) + dial_d + sc(8.0);
    let vals_w = sc(104.0);
    let chart_l = vals_x + vals_w + sc(8.0);
    let ix = pad + sc(14.0);

    // ---- network: dial (log scale), values, mirror chart
    use crate::settings::{HOVER_DISK, HOVER_NET, HOVER_TOP, HOVER_USAGE};
    let down_c = accent(Metric::Down, a.dark);
    let up_c = accent(Metric::Up, a.dark);
    if a.s.hover(HOVER_NET) {
    let nh = sc(DIAL_CARD);
    if vis(y, nh) {
    let r = Rect { l: pad, t: y, r: right, b: y + nh };
    card(c, r, rad, pal, e.hot(r), scale);
    out.hits.push((r, PopupHit::NetSettings));
    if icons {
        let (cx, cy) = ((pad + sc(10.0)) as f32 + dial_d as f32 / 2.0, (y + nh / 2) as f32);
        let size = (nh - sc(12.0)) as f32;
        let lv = crate::liticon::Live { down: log_frac(s.net_down), up: log_frac(s.net_up), ..live };
        crate::liticon::draw(c, pk.net, cx - size / 2.0, cy - size / 2.0, size, &lv, &an, tk);
    } else {
        let (cx, cy) = ((pad + sc(10.0)) as f32 + dial_d as f32 / 2.0, (y + nh / 2) as f32);
        dial(c, cx, cy, 32.0 * scale, 5.5 * scale, log_frac(s.net_down), down_c, pal.track);
        dial(c, cx, cy, 25.5 * scale, 4.0 * scale, log_frac(s.net_up), up_c, pal.track);
        // Decade ticks (KB, MB, GB) between the two arcs (the 2.32 looks draw full rings: no scale).
        for t in [0.0f32, 0.5, 1.0].into_iter().filter(|_| !tk.look.is_new()) {
            let ang = DIAL_A0 + DIAL_SPAN * t;
            let (tx, ty) = (cx + 21.0 * scale * ang.cos(), cy + 21.0 * scale * ang.sin());
            c.stroke_arc(tx, ty, 0.6 * scale, 1.2 * scale, 0.0, std::f32::consts::TAU, pal.dim);
        }
        let (dw, dh) = c.measure(f.small, "\u{25BC}");
        let uw = c.measure(f.small, "\u{25B2}").0;
        let gx = cx as i32 - (dw + uw + sc(1.0)) / 2;
        c.text(f.small, "\u{25BC}", gx, cy as i32 - dh / 2 - sc(3.0), ink(down_c));
        c.text(f.small, "\u{25B2}", gx + dw + sc(1.0), cy as i32 - dh / 2 - sc(3.0), ink(up_c));
        c.text_center(f.caps, "NET", cx as i32, cy as i32 + sc(20.0), pal.dim);
    }
    let vy = y + nh / 2 - sc(19.0);
    value_row(c, f, vals_x, vy, vals_w, "\u{25BC}", &fmt::speed(s.net_down, a.s.unit), true, ink(down_c), pal.dim, scale);
    value_row(c, f, vals_x, vy + sc(22.0), vals_w, "\u{25B2}", &fmt::speed(s.net_up, a.s.unit), false, ink(up_c), pal.dim, scale);
    {
        let cr = Rect { l: chart_l, t: y + sc(14.0), r: right - sc(12.0), b: y + nh - sc(14.0) };
        let tr = [
            Trace { m: Metric::Down, col: down_c, tag: "\u{25BC}" },
            Trace { m: Metric::Up, col: up_c, tag: "\u{25B2}" },
        ];
        chart(c, e, out, cr, Kind::Net, &tr, true);
    }
    }
    y += nh + gap;
    }

    if a.s.hover(HOVER_DISK) {
    // ---- disk: active-time dial, R/W values, mirror chart, drive cells
    let space = has_space(a);
    let dh = sc(DIAL_CARD + if space { DISK_SPACE } else { 0.0 });
    if vis(y, dh) {
    let r = Rect { l: pad, t: y, r: right, b: y + dh };
    card(c, r, rad, pal, e.hot(r), scale);
    out.hits.push((r, PopupHit::ResMon));
    let rd_c = accent(Metric::DiskRead, a.dark);
    let mut wr_c = accent(Metric::DiskWrite, a.dark);
    if wr_c == rd_c {
        wr_c = rd_c.mix(pal.fg, 0.5);
    }
    let nh = sc(DIAL_CARD);
    {
        let (cx, cy) = ((pad + sc(10.0)) as f32 + dial_d as f32 / 2.0, (y + nh / 2) as f32);
        let act = s.disk_active.unwrap_or(0.0);
        let act_c = a.heat(accent(Metric::DiskActive, a.dark), act);
        let v = s.disk_active.map_or("\u{2013}".to_string(), |v| format!("{:.0}%", v));
        let (_, vh) = c.measure(f.bold, &v);
        if icons {
            let size = 52.0 * scale;
            let lv = crate::liticon::Live { v: act, ..live };
            crate::liticon::draw(c, pk.disk, cx - size / 2.0, cy - sc(38.0) as f32, size, &lv, &an, tk);
            c.text_center(f.bold, &v, cx as i32, cy as i32 + sc(20.0) - vh / 2, a.heat_text(pal.fg, act));
        } else {
            dial(c, cx, cy, 30.0 * scale, 6.0 * scale, act / 100.0, act_c, pal.track);
            c.text_center(f.bold, &v, cx as i32, cy as i32 - vh / 2 - sc(2.0), a.heat_text(pal.fg, act));
            c.text_center(f.caps, "DISK", cx as i32, cy as i32 + sc(20.0), pal.dim);
        }
    }
    let vy = y + nh / 2 - sc(19.0);
    value_row(c, f, vals_x, vy, vals_w, "R", &fmt::rate(s.disk_read), true, ink(rd_c), pal.dim, scale);
    value_row(c, f, vals_x, vy + sc(22.0), vals_w, "W", &fmt::rate(s.disk_write), false, ink(wr_c), pal.dim, scale);
    {
        let cr = Rect { l: chart_l, t: y + sc(14.0), r: right - sc(12.0), b: y + nh - sc(14.0) };
        let tr = [Trace { m: Metric::DiskRead, col: rd_c, tag: "R" }, Trace { m: Metric::DiskWrite, col: wr_c, tag: "W" }];
        chart(c, e, out, cr, Kind::Disk, &tr, true);
    }
    if space {
        let drive = std::env::var("SystemDrive").ok().filter(|d| !d.is_empty()).unwrap_or_else(|| "C:".into());
        let pct = s.disk_used_pct.unwrap_or(0.0);
        let free = format!("{} free", fmt::bytes(s.disk_total.saturating_sub(s.disk_used)));
        let ry = y + nh - sc(6.0);
        let (lw, lh) = c.measure(f.bold, &drive);
        c.text(f.bold, &drive, ix, ry, pal.fg);
        let fw = c.measure(f.small, &free).0;
        c.text_right(f.small, &free, right - sc(12.0), ry + sc(1.0), pal.dim);
        // 24 cells, filled for the used share, heat-coloured.
        let (bl, br) = (ix + lw + sc(8.0), right - sc(12.0) - fw - sc(8.0));
        let cell_gap = sc(2.0);
        let cells = 24;
        let cw = (br - bl - cell_gap * (cells - 1)) as f32 / cells as f32;
        if cw >= 1.0 {
            let filled = ((pct / 100.0).clamp(0.0, 1.0) * cells as f32).round() as i32;
            let col = a.heat(accent(Metric::DiskFree, a.dark), pct);
            let (ct, cb) = (ry + (lh - sc(9.0)) / 2, ry + (lh - sc(9.0)) / 2 + sc(9.0));
            for i in 0..cells {
                let l = bl + (i as f32 * (cw + cell_gap as f32)).round() as i32;
                let rr = bl + (i as f32 * (cw + cell_gap as f32) + cw).round() as i32;
                c.fill_round(Rect { l, t: ct, r: rr, b: cb }, 2.0 * scale * e.rk, if i < filled { col } else { pal.track });
            }
        }
    }
    }
    y += dh + gap;
    }

    if a.s.hover(HOVER_USAGE) {
    // ---- data usage: today + month figures, 14-day stacked bars
    let cap = a.cycle_usage();
    let uh = sc(USAGE) + if cap.is_some() { sc(CAP) } else { 0 };
    if vis(y, uh) {
    let r = Rect { l: pad, t: y, r: right, b: y + uh };
    card(c, r, rad, pal, e.hot(r), scale);
    out.hits.push((r, PopupHit::UsageReport));
    let now = usage::today();
    let (yy, mm, _) = usage::ymd(now);
    let today = a.usage.get(now);
    let month = a.usage.month(yy, mm);
    c.text(f.caps, "TODAY", ix, y + sc(12.0), pal.dim);
    let tt = fmt::bytes(today.total());
    let (tf, tt) = c.fit_text(&[f.big, f.mid], &tt, pad + sc(124.0) - sc(8.0) - ix);
    c.numeral(tf, &tt, ix, y + sc(24.0), pal.fg);
    let mlw = c.measure(f.caps, "MONTH").0;
    let (_, bh) = c.measure(f.bold, "0");
    let (_, chh) = c.measure(f.caps, "M");
    c.text(f.caps, "MONTH", ix, y + sc(58.0) + bh - chh - sc(1.0), pal.dim);
    // Both figures end before the day bars.
    let bars_l = pad + sc(124.0) - sc(8.0);
    let mt = fmt::bytes(month.total());
    let (mf, mt) = c.fit_text(&[f.bold, f.small], &mt, bars_l - (ix + mlw + sc(6.0)));
    c.text(mf, &mt, ix + mlw + sc(6.0), y + sc(58.0), pal.fg);
    {
        let br = Rect { l: pad + sc(124.0), t: y + sc(12.0), r: right - sc(12.0), b: y + sc(USAGE) - sc(26.0) };
        let mut days = Vec::with_capacity(USAGE_DAYS);
        let mut d = now;
        for _ in 0..USAGE_DAYS {
            days.push(d);
            d = usage::prev_day(d);
        }
        days.reverse();
        let vals: Vec<usage::Usage> = days.iter().map(|d| a.usage.get(*d)).collect();
        let max = vals.iter().map(|u| u.total()).max().unwrap_or(0).max(1) as f32;
        let bgap = sc(3.0);
        let nd = USAGE_DAYS as i32;
        let bw = (br.w() - bgap * (nd - 1)) as f32 / nd as f32;
        for (i, (day, u)) in days.iter().zip(&vals).enumerate() {
            let l = br.l + (i as f32 * (bw + bgap as f32)).round() as i32;
            let rr = br.l + (i as f32 * (bw + bgap as f32) + bw).round() as i32;
            let col = Rect { l, t: br.t, r: rr, b: br.b };
            let today_bar = i + 1 == USAGE_DAYS;
            let alpha = if today_bar { 255 } else { 160 };
            let th = (u.total() as f32 / max * br.h() as f32).round() as i32;
            let oh = (u.sent as f32 / max * br.h() as f32).round() as i32;
            if u.total() > 0 {
                let top = br.b - th.max(sc(2.0));
                c.fill_round(Rect { t: top, ..col }, 2.0 * scale * e.rk, down_c.with_a(alpha));
                if oh > 0 {
                    c.fill_rect(Rect { t: br.b - oh, ..col }, up_c.with_a(alpha));
                }
            } else {
                c.fill_rect(Rect { t: br.b - sc(1.0), ..col }, pal.track);
            }
            // Hover: whole column, tooltip with the day's split.
            let hit = Rect { l: l - bgap / 2, r: rr + bgap - bgap / 2, ..col };
            out.hits.push((hit, PopupHit::Chart));
            if e.hot(hit) {
                c.stroke_round(Rect { t: br.b - th.max(sc(2.0)) - 1, b: br.b + 1, l: l - 1, r: rr + 1 }, 3.0 * scale, pal.fg.with_a(150));
                let (_, dm, dd) = usage::ymd(*day);
                let label = if today_bar {
                    "Today".to_string()
                } else {
                    format!("{} {}", MONTHS[(dm.clamp(1, 12) - 1) as usize], dd)
                };
                out.tip = Some(Tip {
                    x: (l + rr) / 2,
                    r: Rect { t: br.t, b: br.b, ..hit },
                    text: format!(
                        "{} \u{00B7} {}   \u{25BC} {}  \u{25B2} {}",
                        label,
                        fmt::bytes(u.total()),
                        fmt::bytes(u.recv),
                        fmt::bytes(u.sent)
                    ),
                });
            }
        }
        // Legend, right-aligned under the bars.
        let ly = br.b + sc(7.0);
        let mut lx = right - sc(12.0);
        let (dw, dh) = c.measure(f.small, "14 days");
        lx -= dw;
        c.text(f.small, "14 days", lx, ly, pal.dim);
        let sq = sc(7.0);
        for (t, col) in [("out", up_c), ("in", down_c)] {
            let tw = c.measure(f.small, t).0;
            lx -= sc(10.0) + tw;
            c.text(f.small, t, lx, ly, pal.dim);
            lx -= sq + sc(4.0);
            c.fill_round(Rect { l: lx, t: ly + (dh - sq) / 2, r: lx + sq, b: ly + (dh - sq) / 2 + sq }, 2.0 * scale * e.rk, col);
        }
    }
    if let Some((used, pct)) = cap {
        let by = y + sc(USAGE);
        let label = format!("{} of {:.0} GB  ({:.0}%)", fmt::bytes(used), a.s.data_cap_gb, pct);
        let lw = c.measure(f.small, &label).0;
        let bar = Rect { l: ix, t: by, r: right - sc(14.0) - lw - sc(10.0), b: by + sc(8.0) };
        let col = a.heat(accent(Metric::Down, a.dark), pct as f32);
        c.meter(bar, (pct / 100.0).min(1.0) as f32, col, pal.track);
        c.text(f.small, &label, right - sc(14.0) - lw, by - sc(4.0), pal.dim);
    }
    }
    y += uh + gap;

    // ---- which apps moved the most today
    let top = crate::appuse::top_today(TOP_DATA);
    if !top.is_empty() {
    let th = sc(top_data_h(top.len()));
    if vis(y, th) {
    crate::appicons::want(top.iter().map(|t| t.0.path.as_str()));
    let r = Rect { l: pad, t: y, r: right, b: y + th };
    card(c, r, rad, pal, e.hot(r), scale);
    out.hits.push((r, PopupHit::DataUse));
    c.text(f.caps, "TOP DATA TODAY", ix, y + sc(12.0), pal.dim);
    let inner_r = right - sc(14.0);
    let av = sc(18.0);
    let name_x = ix + av + sc(8.0);
    let name_w = sc(104.0);
    let val_w = top.iter().map(|t| c.measure(f.small, &fmt::bytes(t.1.total())).0).max().unwrap_or(0);
    let (bar_l, bar_r) = (name_x + name_w + sc(8.0), inner_r - val_w - sc(8.0));
    let most = top[0].1.total().max(1) as f32;
    let nh = c.measure(f.small, "Ag").1;
    for (j, (app, b)) in top.iter().enumerate() {
        let mid = y + sc(34.0) + j as i32 * sc(PROC_ROW) + sc(PROC_ROW) / 2;
        let ar = Rect { l: ix, t: mid - av / 2, r: ix + av, b: mid - av / 2 + av };
        crate::appicons::draw(c, ar, &app.path, &app.name, f.caps, 5.0 * scale * e.rk, avatar_col(&app.name), tk.on(avatar_col(&app.name)));
        let nm = c.ellipsize(f.small, &app.name, name_w);
        c.text(f.small, &nm, name_x, mid - nh / 2, pal.fg);
        let bh = sc(6.0);
        let bar = Rect { l: bar_l, t: mid - bh / 2, r: bar_r, b: mid - bh / 2 + bh };
        if bar.w() > 0 {
            c.meter(bar, b.total() as f32 / most, down_c, pal.track);
        }
        c.text_right(f.small, &fmt::bytes(b.total()), inner_r, mid - nh / 2, pal.dim);
    }
    }
    y += th + gap;
    }
    }

    if a.s.hover(HOVER_TOP) {
    // ---- top processes: one list, CPU / Memory / Disk tabs, bars
    let ph = sc(PROCS);
    if vis(y, ph) {
    card(c, Rect { l: pad, t: y, r: right, b: y + ph }, rad, pal, false, scale);
    c.text(f.caps, "TOP", ix, y + sc(14.0), pal.dim);
    let tabs: [(&str, Rgba); 3] = [
        ("CPU", accent(Metric::Cpu, a.dark)),
        ("Memory", accent(Metric::Ram, a.dark)),
        ("Disk", accent(Metric::DiskRead, a.dark)),
    ];
    let sel = (a.popup_top as usize).min(2);
    {
        let dot = sc(6.0);
        let widths: Vec<i32> = tabs.iter().map(|(t, _)| c.measure(f.small, t).0 + dot + sc(5.0) + sc(18.0)).collect();
        let total = widths.iter().sum::<i32>() + sc(4.0);
        let tr = Rect { l: right - sc(10.0) - total, t: y + sc(8.0), r: right - sc(10.0), b: y + sc(8.0) + chip_h };
        if look_chip(c, tk, scale, tr, false, false).is_none() {
            c.fill_round(tr, chip_h as f32 / 2.0, pal.chip);
        }
        let mut sx = tr.l + sc(2.0);
        for (i, ((label, col), w)) in tabs.iter().zip(&widths).enumerate() {
            let seg = Rect { l: sx, t: tr.t + sc(2.0), r: sx + w, b: tr.b - sc(2.0) };
            let on = i == sel;
            let mut sel_ink = None;
            if on {
                sel_ink = look_chip(c, tk, scale, seg, true, e.hot(seg));
                if sel_ink.is_none() {
                    c.fill_round(seg, seg.h() as f32 / 2.0, pal.fg.with_a(if a.dark { 46 } else { 34 }));
                }
            }
            let (tw, th) = c.measure(f.small, label);
            let cx = seg.l + (seg.w() - tw - dot - sc(5.0)) / 2;
            let my = seg.t + seg.h() / 2;
            c.fill_round(Rect { l: cx, t: my - dot / 2, r: cx + dot, b: my - dot / 2 + dot }, dot as f32 / 2.0, *col);
            let tc = sel_ink.unwrap_or(if on || e.hot(seg) { pal.fg } else { pal.dim });
            c.text(f.small, label, cx + dot + sc(5.0), seg.t + (seg.h() - th) / 2, tc);
            out.hits.push((seg, PopupHit::TopTab(i as u8)));
            sx += w;
        }
    }
    {
        // (pid, name, value for the bar, shown text)
        let rows: Vec<(u32, &str, f64, String)> = match sel {
            0 => s.top_cpu.iter().map(|p| (p.pid, p.name.as_str(), p.cpu as f64, format!("{:.1}%", p.cpu))).collect(),
            1 => s.top_mem.iter().map(|p| (p.pid, p.name.as_str(), p.mem as f64, fmt::bytes(p.mem))).collect(),
            _ => s.top_io.iter().map(|p| (p.pid, p.name.as_str(), p.io_bps, fmt::rate(p.io_bps))).collect(),
        };
        let bar_c = tabs[sel].1;
        let max = rows.iter().map(|r| r.2).fold(0.0f64, f64::max);
        let inner_r = right - sc(14.0);
        let av = sc(18.0);
        let name_x = ix + av + sc(8.0);
        let name_w = sc(92.0);
        // The value column fits the widest value shown (a wide face needs more than 64).
        let val_w = rows.iter().take(5).map(|r| c.measure(f.small, &r.3).0).fold(sc(64.0), i32::max);
        let (bar_l, bar_r) = (name_x + name_w + sc(8.0), inner_r - val_w - sc(8.0));
        if rows.is_empty() {
            c.text(f.small, "\u{2013}", ix, y + sc(40.0), pal.dim);
        }
        for (j, (pid, name, v, text)) in rows.iter().take(5).enumerate() {
            let ry = y + sc(36.0) + j as i32 * sc(PROC_ROW);
            let row = Rect { l: ix - sc(5.0), t: ry, r: inner_r + sc(5.0), b: ry + sc(PROC_ROW) };
            out.hits.push((row, PopupHit::Proc(*pid)));
            if e.hot(row) {
                c.fill_round(row, 5.0 * scale * e.rk, pal.chip);
            }
            let mid = ry + sc(PROC_ROW) / 2;
            // Avatar: first letter on a colour picked from the name.
            let ar = Rect { l: ix, t: mid - av / 2, r: ix + av, b: mid - av / 2 + av };
            c.fill_round(ar, 5.0 * scale * e.rk, avatar_col(name));
            let initial: String = name.chars().next().map_or(String::new(), |ch| ch.to_uppercase().collect());
            let (_, ih) = c.measure(f.caps, &initial);
            c.text_center(f.caps, &initial, ar.l + av / 2, mid - ih / 2, tk.on(avatar_col(name)));
            let (_, nh) = c.measure(f.small, "Ag");
            let nm = c.ellipsize(f.small, name, name_w);
            c.text(f.small, &nm, name_x, mid - nh / 2, pal.fg);
            let bh = sc(6.0);
            let track = Rect { l: bar_l, t: mid - bh / 2, r: bar_r, b: mid - bh / 2 + bh };
            if track.w() > 0 {
                let frac = if max > 0.0 { (v / max).clamp(0.0, 1.0) as f32 } else { 0.0 };
                c.meter(track, frac, bar_c, pal.track);
            }
            c.text_right(f.small, text, inner_r, mid - nh / 2, pal.dim);
        }
    }
    }
    y += ph + gap;
    }

    // ---- everything else picked on the Monitor pages, in the order it was picked
    if let Some(b) = board {
        let at = e.hover.filter(|p| p.1 >= e.body_t);
        out.hits.extend(b.draw(c, pad, y, lim, a.dark, at).into_iter().map(|(r, d)| (r, PopupHit::Dev(d))));
    }
}

// ================================================================ input

fn hit_index(a: &App, x: i32, y: i32) -> Option<usize> {
    a.popup_hits.iter().rposition(|(r, _)| r.contains(x, y))
}

/// Topmost region at (x, y); with `clickable`, charts let clicks fall through
/// to their card.
fn hit_at(a: &App, x: i32, y: i32, clickable: bool) -> Option<PopupHit> {
    a.popup_hits
        .iter()
        .rev()
        .find(|(r, h)| r.contains(x, y) && !(clickable && *h == PopupHit::Chart))
        .map(|(_, h)| *h)
}

fn on_mouse_move(hwnd: HWND, l: LPARAM) {
    let Some(a) = crate::app::app() else { return };
    if !a.popup_tracking {
        let mut t = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        a.popup_tracking = unsafe { TrackMouseEvent(&mut t) } != 0;
    }
    let (x, y) = (get_x(l), get_y(l));
    if let Some(off) = a.popup_drag {
        drag_to(a, hwnd, y - off);
        return;
    }
    // Repaint only when the hovered region (or the position inside a chart) changed.
    let key = |a: &App, p: Option<(i32, i32)>| {
        p.map(|(x, y)| {
            let i = hit_index(a, x, y);
            let in_chart = i.is_some_and(|i| a.popup_hits[i].1 == PopupHit::Chart);
            let bar = a.popup_scroll.max > 0 && x >= sc(a, W) - sc(a, PAD) && y >= body_top(scale(a));
            (i, if in_chart { x } else { 0 }, bar)
        })
    };
    let old = key(a, a.popup_hover);
    a.popup_hover = Some((x, y));
    if key(a, a.popup_hover) != old {
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

fn on_mouse_leave(hwnd: HWND) {
    if let Some(a) = crate::app::app() {
        a.popup_tracking = false;
        if !a.popup_pinned {
            a.hide_popup_soon();
        }
        if a.popup_hover.take().is_some() {
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
    }
}

fn on_set_cursor(hwnd: HWND) -> bool {
    let Some(a) = crate::app::app() else {
        return false;
    };
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt);
        ScreenToClient(hwnd, &mut pt);
    }
    let hand = matches!(
        hit_at(a, pt.x, pt.y, true),
        Some(PopupHit::Range(_) | PopupHit::TopTab(_) | PopupHit::TaskMgr | PopupHit::ResMon | PopupHit::NetSettings | PopupHit::UsageReport | PopupHit::DataUse | PopupHit::Monitor | PopupHit::Dev(_))
    );
    unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), if hand { IDC_HAND } else { IDC_ARROW })) };
    true
}

fn on_click(hwnd: HWND, l: LPARAM) {
    let Some(a) = crate::app::app() else { return };
    match hit_at(a, get_x(l), get_y(l), true) {
        Some(PopupHit::Range(secs)) => {
            a.popup_range = secs;
            update(a, true);
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        Some(PopupHit::TopTab(i)) => {
            a.popup_top = i;
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        Some(PopupHit::TileStyle(on)) => {
            if a.m.s.tile_icons != on {
                a.m.s.tile_icons = on;
                a.save_settings();
                crate::settings_ui::tiles_changed(on);
            }
            unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        }
        // CPU, memory, GPU, disk and network open the detailed Monitor page.
        Some(PopupHit::TaskMgr | PopupHit::ResMon | PopupHit::NetSettings | PopupHit::Monitor) => {
            hide(a);
            crate::settings_ui::open(a, crate::nav::Page::Monitor);
        }
        Some(PopupHit::Dev(d)) => {
            hide(a);
            crate::settings_ui::open_dev(a, d);
        }
        Some(PopupHit::DataUse) => {
            hide(a);
            crate::settings_ui::open(a, crate::nav::Page::DataUse);
        }
        Some(PopupHit::UsageReport) => {
            hide(a);
            crate::report::open(a);
        }
        _ => hide(a),
    }
}

/// Repaint the panel if it is open (a setting changed elsewhere: an icon, what it shows).
pub fn refresh() {
    if let Some(a) = crate::app::app() {
        if a.popup_open() {
            reposition(a);
        }
    }
}

// ================================================================ scrolling

/// The wheel over the window (it never has the focus: Windows sends the wheel to the window under
/// the pointer).
fn on_wheel(hwnd: HWND, delta: i32) {
    let Some(a) = crate::app::app() else { return };
    let view = size(a).1 - body_top(scale(a));
    let step = crate::scroll::wheel_px(sc(a, 34.0), view);
    if a.popup_drag.is_some() || !a.popup_scroll.wheel(delta, step, std::time::Instant::now()) {
        return;
    }
    if !crate::settings_ui::animations_on() {
        let t = a.popup_scroll.target;
        a.popup_scroll.jump(t);
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
        return;
    }
    if !a.popup_scrolling {
        a.popup_scrolling = true;
        a.popup_scroll.begin();
        crate::vsync::start(crate::vsync::Clock::Popup, hwnd);
    }
}

/// One frame of the scroll.
fn on_frame(hwnd: HWND) {
    if let Some(a) = crate::app::app() {
        if a.popup_scrolling {
            let was = a.popup_scroll.px();
            let busy = a.popup_scroll.tick(std::time::Instant::now());
            if !busy {
                a.popup_scrolling = false;
                crate::vsync::stop(crate::vsync::Clock::Popup);
            }
            // Something else asked for a repaint meanwhile, or it came to rest (hover follows now):
            // the whole window. Else just the move.
            let pending = unsafe { GetUpdateRect(hwnd, std::ptr::null_mut(), 0) } != 0;
            if !busy || pending || was != a.popup_scroll.px() {
                SCROLL_ONLY.with(|f| f.set(busy && !pending));
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                    UpdateWindow(hwnd);
                }
                SCROLL_ONLY.with(|f| f.set(false));
            }
        }
    }
    crate::vsync::ack(crate::vsync::Clock::Popup);
}

/// Press on the scroll bar: grab the thumb, or page toward the press.
fn on_down(hwnd: HWND, l: LPARAM) {
    let Some(a) = crate::app::app() else { return };
    let (x, y) = (get_x(l), get_y(l));
    let (w, h) = size(a);
    let Some((track, thumb)) = scrollbar(a, w, h, scale(a), true) else { return };
    if !track.contains(x, y) {
        return;
    }
    let off = if y >= thumb.t && y < thumb.b { y - thumb.t } else { thumb.h() / 2 };
    a.popup_drag = Some(off);
    unsafe { SetCapture(hwnd) };
    drag_to(a, hwnd, y - off);
}

/// The thumb's top was dragged to client `top`.
fn drag_to(a: &mut App, hwnd: HWND, top: i32) {
    let (w, h) = size(a);
    if let Some((track, thumb)) = scrollbar(a, w, h, scale(a), true) {
        let room = (track.h() - thumb.h()).max(1) as f32;
        let to = ((top - track.t) as f32 / room).clamp(0.0, 1.0) * a.popup_scroll.max as f32;
        a.popup_scroll.jump(to.round() as i32);
        unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
    }
}

fn on_right_click(l: LPARAM) {
    let row = crate::app::app().and_then(|a| match hit_at(a, get_x(l), get_y(l), true) {
        Some(PopupHit::Proc(pid)) => Some(pid),
        _ => None,
    });
    if let Some(pid) = row {
        proc_menu(pid);
        return;
    }
    if let Some(a) = crate::app::app() {
        hide(a);
        let owner = a.hwnd;
        let mut pt = POINT { x: 0, y: 0 };
        unsafe {
            GetCursorPos(&mut pt);
            PostMessageW(owner, crate::tray::WM_TRAY, ((pt.y as u16 as usize) << 16) | pt.x as u16 as usize, WM_CONTEXTMENU as isize);
        }
    }
}

// ================================================================ process actions

const ID_END: usize = 1;
const ID_LOCATION: usize = 2;

fn proc_name(a: &App, pid: u32) -> String {
    let s = &a.snap;
    s.top_cpu
        .iter()
        .chain(&s.top_mem)
        .chain(&s.top_io)
        .find(|p| p.pid == pid)
        .map(|p| p.name.clone())
        // The Monitor page lists every process.
        .or_else(|| a.detail().procs.iter().find(|p| p.pid == pid).map(|p| p.name.clone()))
        .unwrap_or_else(|| format!("PID {}", pid))
}

pub(crate) fn image_path(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n);
        CloseHandle(h);
        (ok != 0).then(|| String::from_utf16_lossy(&buf[..(n as usize).min(buf.len())]))
    }
}

fn message(owner: HWND, text: &str, title: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide(title));
    unsafe { MessageBoxW(owner, t.as_ptr(), c.as_ptr(), flags | MB_TOPMOST | MB_SETFOREGROUND) }
}

/// Right-click menu for a process row. Runs nested message loops (menu,
/// message boxes): no `&mut App` is held across them.
pub(crate) fn proc_menu(pid: u32) {
    let (owner, name) = match crate::app::app() {
        Some(a) => (a.hwnd, proc_name(a, pid)),
        None => return,
    };
    let cmd = unsafe {
        let hm = CreatePopupMenu();
        let title = wide(&format!("{} ({})", name.replace('&', "&&"), pid));
        AppendMenuW(hm, MF_STRING | MF_GRAYED, 0, title.as_ptr());
        AppendMenuW(hm, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(hm, MF_STRING, ID_END, wide("End task").as_ptr());
        AppendMenuW(hm, MF_STRING, ID_LOCATION, wide("Open file location").as_ptr());
        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        if let Some(a) = crate::app::app() {
            a.menu_open = true;
        }
        SetForegroundWindow(owner);
        let cmd = TrackPopupMenuEx(hm, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, owner, std::ptr::null());
        DestroyMenu(hm);
        PostMessageW(owner, WM_NULL, 0, 0);
        if let Some(a) = crate::app::app() {
            a.menu_open = false;
        }
        cmd as usize
    };
    match cmd {
        ID_END => end_task(owner, pid, &name),
        ID_LOCATION => match image_path(pid) {
            Some(p) => shell_open("explorer.exe", Some(&format!("/select,\"{}\"", p))),
            None => {
                message(
                    owner,
                    &format!("Couldn't find the location of \"{}\".\n\nThe process may have exited or may be protected.", name),
                    "Open file location",
                    MB_OK | MB_ICONINFORMATION,
                );
            }
        },
        _ => {}
    }
}

/// End a process the user already confirmed (the flyout's hold-to-confirm). Same checks as the
/// menu's End task: the PID must still be that program. Returns whether Windows let it end.
pub(crate) fn end_task_confirmed(pid: u32, name: &str) -> bool {
    if let Some(p) = image_path(pid) {
        let stem = std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if !stem.eq_ignore_ascii_case(name) {
            return false;
        }
    }
    let ok = unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        !h.is_null() && {
            let r = TerminateProcess(h, 1);
            CloseHandle(h);
            r != 0
        }
    };
    if let Some(a) = crate::app::app() {
        a.ach_task_ended(ok);
    }
    ok
}

fn end_task(owner: HWND, pid: u32, name: &str) {
    // The 2.32 looks ask in the app, in their own style: hold End task to confirm.
    if crate::look::current().is_new() {
        if let Some(a) = crate::app::app() {
            if crate::flyout::confirm_end(a, pid, name) {
                return;
            }
        }
    }
    // The list may be a moment stale: make sure the PID still is that program.
    if let Some(p) = image_path(pid) {
        let stem = std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if !stem.eq_ignore_ascii_case(name) {
            message(owner, &format!("\"{}\" is no longer running.", name), "End task", MB_OK | MB_ICONINFORMATION);
            return;
        }
    }
    let ask = format!("End \"{}\" (PID {})?\n\nAny unsaved data in this program will be lost.", name, pid);
    if message(owner, &ask, "End task", MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return;
    }
    let ok = unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        !h.is_null() && {
            let r = TerminateProcess(h, 1);
            CloseHandle(h);
            r != 0
        }
    };
    if let Some(a) = crate::app::app() {
        a.ach_task_ended(ok);
    }
    if !ok {
        message(
            owner,
            &format!("Couldn't end \"{}\".\n\nIt is protected, or ending it requires administrator rights.", name),
            "End task",
            MB_OK | MB_ICONERROR,
        );
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            if let Some(a) = crate::app::app() {
                let _p = crate::perf::span("popup_paint");
                paint(a, hwnd);
            } else {
                let mut ps = std::mem::zeroed();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
            }
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as isize,
        WM_MOUSEMOVE => {
            on_mouse_move(hwnd, l);
            0
        }
        WM_MOUSELEAVE => {
            on_mouse_leave(hwnd);
            0
        }
        WM_SETCURSOR if loword(l as usize) as u32 == HTCLIENT => {
            if on_set_cursor(hwnd) {
                1
            } else {
                DefWindowProcW(hwnd, msg, w, l)
            }
        }
        WM_MOUSEWHEEL => {
            on_wheel(hwnd, (w >> 16) as u16 as i16 as i32);
            0
        }
        crate::vsync::WM_APP_FRAME => {
            on_frame(hwnd);
            0
        }
        WM_LBUTTONDOWN => {
            on_down(hwnd, l);
            0
        }
        WM_CAPTURECHANGED => {
            if let Some(a) = crate::app::app() {
                a.popup_drag = None;
            }
            0
        }
        WM_LBUTTONUP => {
            if crate::app::app().is_some_and(|a| a.popup_drag.take().is_some()) {
                ReleaseCapture();
                InvalidateRect(hwnd, std::ptr::null(), 0);
                return 0;
            }
            on_click(hwnd, l);
            0
        }
        WM_RBUTTONUP => {
            on_right_click(l);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w, l),
    }
}

#[cfg(test)]
mod tests {
    //! Text in the tray popup's fixed boxes, with every look's own fonts.
    use super::*;
    use crate::look::Look;

    fn tw(f: HFONT, s: &str) -> i32 {
        crate::render::measure_text(f, s).0
    }

    /// Any number of items fits any screen: the window stops at the work area and scrolls.
    #[test]
    fn height_stops_at_the_work_area() {
        // 2560 x 1440 at 150 %, taskbar 72 px at the bottom, strip inside it.
        let work = Rect { l: 0, t: 0, r: 2560, b: 1368 };
        let strip = Rect { l: 1800, t: 1374, r: 2100, b: 1434 };
        let (g, tg, least) = (15, 5, 480);
        let h = tallest(work, strip, Some(Edge::Bottom), g, tg, least);
        assert_eq!(h, 1368 - 5 - 15, "5 px from the taskbar, the margin at the top");
        // Placed at the bottom limit it starts at the top margin and ends above the taskbar.
        let top = work.b - tg - h;
        assert_eq!(top, work.t + g);
        // Taskbar on top, strip inside it.
        let work2 = Rect { l: 0, t: 72, r: 2560, b: 1440 };
        let h = tallest(work2, Rect { l: 0, t: 6, r: 300, b: 66 }, Some(Edge::Top), g, tg, least);
        assert_eq!(h, 1440 - 15 - 77);
        // An auto-hidden taskbar keeps no work area: still clear of the strip.
        let full = Rect { l: 0, t: 0, r: 2560, b: 1440 };
        assert_eq!(tallest(full, strip, Some(Edge::Bottom), g, tg, least), 1374 - 5 - 15);
        // Taskbar on a side: the whole height.
        assert_eq!(tallest(full, Rect { l: 0, t: 1000, r: 60, b: 1400 }, Some(Edge::Left), g, tg, least), 1410);
        // A floating widget: the bigger side of it, or beside it when neither has room.
        assert_eq!(tallest(full, Rect { l: 500, t: 900, r: 800, b: 940 }, None, g, tg, least), 900 - 5 - 15);
        assert_eq!(tallest(full, Rect { l: 500, t: 400, r: 800, b: 1000 }, None, g, tg, least), 1410);
        // A second monitor left of and above the first (negative coordinates).
        let work3 = Rect { l: -1920, t: -300, r: 0, b: 740 };
        assert_eq!(tallest(work3, Rect { l: -600, t: 745, r: -300, b: 775 }, Some(Edge::Bottom), 10, tg, 320), 740 - 5 + 290);
        // Content taller than that scrolls by exactly the rest; shorter content does not scroll.
        let mut s = crate::scroll::Scroll::default();
        let content = 9000;
        s.set_max(content - content.min(1348));
        assert_eq!(s.max, 9000 - 1348);
        s.jump(i32::MAX);
        assert_eq!(content - s.px(), 1348, "the last item ends at the window's end");
        s.set_max(700 - 700.min(1348));
        assert_eq!((s.max, s.px()), (0, 0));
    }

    #[test]
    fn popup_text_fits_every_look() {
        assert!(crate::fonts::ready(), "bundled fonts did not load");
        for scale in [1.0f32, 1.25, 1.5, 2.0] {
            let sc = |v: f32| (v * scale).round() as i32;
            for look in Look::ALL {
                let f = Fonts::make_for(scale, true, look);
                let ctx = |what: &str| format!("{look:?} at {scale}x: {what}");
                let (pad, right) = (sc(PAD), sc(W) - sc(PAD));
                // Header: name block, then the range control, on one line.
                let name_x = pad + sc(HEADER) + sc(9.0);
                let min_x = name_x + tw(f.bold, "Resource Monitor").max(tw(f.small, "by Emulsion Labs")) + sc(14.0);
                let range: i32 = RANGES.iter().map(|(t, _)| tw(f.small, t) + sc(16.0)).sum::<i32>() + sc(4.0);
                assert!(min_x + range <= right, "{}", ctx("header"));
                // Dial card values: the number whole in one of its sizes, with its unit.
                let vals_w = sc(104.0);
                for t in ["88.8 MB/s", "888 Kbps", "888 B/s", "88.8 Gbps", "88888 KB/s"] {
                    let (n, u) = split_unit(t);
                    let room = vals_w - sc(12.0).max(tw(f.caps, "\u{25BC}") + sc(4.0)) - sc(4.0) - tw(f.small, &u);
                    assert!([f.mid, f.bold, f.small].iter().any(|&x| tw(x, &n) <= room), "{}", ctx(t));
                }
                // Today / month figures end before the 14-day bars.
                let ix = pad + sc(14.0);
                let bars_l = pad + sc(124.0) - sc(8.0);
                assert!(tw(f.big, "88.8 GB") <= bars_l - ix, "{}", ctx("today"));
                assert!(tw(f.bold, "88.8 GB") <= bars_l - (ix + tw(f.caps, "MONTH") + sc(6.0)), "{}", ctx("month"));
                // Top list: values right of the bars, names in their column.
                assert!(tw(f.small, "888 MB/s") <= sc(64.0) + sc(8.0), "{}", ctx("top value"));
            }
        }
    }
}
