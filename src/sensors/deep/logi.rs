//! Logitech battery levels over HID++ 2.0, the protocol Logi Options+ and Solaar use.
//!
//! Windows shows no level for most Logitech mice and keyboards (MX Master, MX Keys, ...):
//! they report it only over Logitech's own HID++ channel, not the standard Bluetooth
//! battery service. That channel is a vendor HID collection any user may open, so this
//! needs no admin, driver or Logitech software:
//! * Bluetooth direct: usage page 0xFF43, device index 0xFF.
//! * Unifying / Bolt / Lightspeed receiver: usage page 0xFF00, device index 1..=6.
//!
//! Only read requests are sent: root `getFeature`, device name / type (0x0005) and battery
//! (0x1004 Unified Battery, else 0x1000 Battery Status, else 0x1001 Battery Voltage).
//! Every reply is bounded by a short timeout; an asleep or missing device just times out.
//! Runs on the Bluetooth reader thread, never on the sensor or UI thread.

use super::bluetooth::Kind;
use crate::util::from_wide;
use std::collections::HashMap;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW, CM_Get_Device_Interface_PropertyW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetPreparsedData, HidP_GetCaps, GUID_DEVINTERFACE_HID, HIDP_CAPS,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROP_TYPE_STRING};
use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

/// One Logitech device that answered.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogiDev {
    /// Stable key: receiver path + slot, or the Bluetooth HID path.
    pub key: String,
    pub name: String,
    pub kind: Kind,
    pub battery: Option<u8>,
    pub charging: Option<bool>,
    /// Container id of the HID node (Bluetooth direct: the same as the paired device's).
    pub container: Option<u128>,
    /// Reached through a USB receiver, not Bluetooth.
    pub receiver: bool,
    /// The battery reply as sent, for the debug report ("1004: 50 08 00 00 ...").
    pub raw: String,
}

const VID_LOGITECH: &str = "046d";
/// HID++ report ids: short (7 bytes) and long (20 bytes).
const SHORT: u8 = 0x10;
const LONG: u8 = 0x11;
const LONG_LEN: usize = 20;
/// Software id in the low nibble of every request, so our replies are told apart from
/// Logi Options+'s (it uses other ids).
const SWID: u8 = 0x0E;
/// One request's wait for its reply. A sleeping wireless device does not answer at all.
const REPLY_MS: u64 = 250;
/// A receiver slot that gave no answer is asked again only after this long.
const SLOT_RETRY: Duration = Duration::from_secs(120);
/// A device that answered within this long is asked on every read (a cable plugged in,
/// asleep), and its last level is kept meanwhile instead of vanishing.
/// Wireless Logitech mice sleep within seconds of not being moved and then answer nothing
/// (seen on Rajhans's MX Master 4 on its cable): the level a sleeping device last gave
/// stays, as Logi Options+ shows it.
const KEEP: Duration = Duration::from_secs(2 * 3600);
/// USB device index of a device on a cable (not through a receiver slot).
const WIRED: u8 = 0xFF;

// HID++ 2.0 feature ids.
const F_ROOT: u16 = 0x0000;
const F_NAME: u16 = 0x0005;
const F_BATTERY_STATUS: u16 = 0x1000;
const F_BATTERY_VOLTAGE: u16 = 0x1001;
const F_UNIFIED_BATTERY: u16 = 0x1004;

/// What stays known about a device between reads: feature indexes, name, type.
#[derive(Clone, Default)]
struct Known {
    name: String,
    kind: Kind,
    /// (feature id, index) of the battery feature in use.
    battery: Option<(u16, u8)>,
}

/// Cache across reads, so a read is one battery request per device.
#[derive(Default)]
pub struct Logi {
    known: HashMap<String, Known>,
    /// Receiver slots that did not answer, and when.
    quiet: HashMap<String, Instant>,
    /// The last answer of each device, and when.
    last: HashMap<String, (LogiDev, Instant)>,
}

impl Logi {
    /// Start from the levels the last run saw (a sleeping mouse answers nothing at start).
    pub fn seed(&mut self, devs: Vec<LogiDev>) {
        for d in devs {
            let key = format!("seed#{}", d.name);
            self.last.insert(key, (d, Instant::now()));
        }
    }

    /// Every Logitech device that answers right now.
    pub fn read(&mut self) -> Vec<LogiDev> {
        let mut out = Vec::new();
        for ch in channels() {
            // USB: receiver slots 1..=6, and 0xFF for a device on its own cable.
            let slots: Vec<u8> = if ch.receiver { (1..=6).chain([WIRED]).collect() } else { vec![WIRED] };
            for idx in slots {
                let key = format!("{}#{idx}", ch.group);
                let recent = self.last.get(&key).is_some_and(|x| x.1.elapsed() < KEEP);
                if ch.receiver && !recent {
                    if let Some(t) = self.quiet.get(&key) {
                        if t.elapsed() < SLOT_RETRY {
                            continue;
                        }
                    }
                }
                match self.read_one(&ch, idx, &key) {
                    Some(d) => {
                        self.quiet.remove(&key);
                        self.last.insert(key, (d.clone(), Instant::now()));
                        out.push(d);
                    }
                    None => {
                        self.known.remove(&key);
                        if ch.receiver && !recent {
                            self.quiet.insert(key, Instant::now());
                        }
                    }
                }
            }
        }
        self.with_kept(out)
    }

    /// `out` (the devices that answered now) plus each device that just stopped answering
    /// (cable plugged in, receiver re-linking, a short sleep) with its last level for a while,
    /// unless it answers elsewhere already. No hardware: the tests call it directly.
    fn with_kept(&mut self, mut out: Vec<LogiDev>) -> Vec<LogiDev> {
        self.last.retain(|_, x| x.1.elapsed() < KEEP);
        for (key, (d, _)) in &self.last {
            if !out.iter().any(|o| o.key == *key || o.name == d.name) {
                out.push(d.clone());
            }
        }
        out
    }

    fn read_one(&mut self, ch: &Channel, idx: u8, key: &str) -> Option<LogiDev> {
        if !self.known.contains_key(key) {
            let k = discover(ch, idx)?;
            self.known.insert(key.to_string(), k);
        }
        let k = self.known.get(key)?.clone();
        let (battery, charging, raw) = match k.battery {
            // A second try: a device waking up can miss the first.
        Some((f, i)) => match read_battery(ch, idx, f, i).or_else(|| read_battery(ch, idx, f, i)) {
                Some(b) => b,
                None => {
                    // No reply: asleep, switched off or moved to another host.
                    self.known.remove(key);
                    return None;
                }
            },
            // Answers but has no battery feature (a receiver itself, a wired device).
            None => return None,
        };
        Some(LogiDev {
            key: key.to_string(),
            name: k.name,
            kind: k.kind,
            battery,
            charging,
            container: ch.container,
            receiver: ch.receiver,
            raw,
        })
    }
}

/// First contact: feature indexes, name and type. `None` when nothing answers.
fn discover(ch: &Channel, idx: u8) -> Option<Known> {
    let name_ix = feature(ch, idx, F_NAME)?;
    let mut k = Known::default();
    if let Some(ni) = name_ix {
        k.name = device_name(ch, idx, ni).unwrap_or_default();
        k.kind = ch
            .call(idx, ni, 2, &[])
            .map(|r| kind_from_type(r[0]))
            .unwrap_or_default();
    }
    for f in [F_UNIFIED_BATTERY, F_BATTERY_STATUS, F_BATTERY_VOLTAGE] {
        if let Some(Some(i)) = feature(ch, idx, f) {
            k.battery = Some((f, i));
            break;
        }
    }
    if k.name.is_empty() {
        k.name = "Logitech device".into();
    }
    Some(k)
}

/// Root `getFeature`: `None` = no reply, `Some(None)` = the device lacks the feature.
fn feature(ch: &Channel, idx: u8, id: u16) -> Option<Option<u8>> {
    let r = ch.call(idx, 0, 0, &id.to_be_bytes())?;
    Some((r[0] != 0 || id == F_ROOT).then_some(r[0]))
}

/// Feature 0x0005: name length, then 16 characters per call.
fn device_name(ch: &Channel, idx: u8, ni: u8) -> Option<String> {
    let len = ch.call(idx, ni, 0, &[])?[0] as usize;
    let mut bytes = Vec::with_capacity(len);
    while bytes.len() < len.min(64) {
        let r = ch.call(idx, ni, 1, &[bytes.len() as u8])?;
        let take = (len - bytes.len()).min(16);
        bytes.extend_from_slice(&r[..take]);
        if take == 0 {
            break;
        }
    }
    let s = String::from_utf8_lossy(&bytes).trim_matches(char::from(0)).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// (percent, charging) from whichever battery feature the device has.
fn read_battery(ch: &Channel, idx: u8, f: u16, i: u8) -> Option<(Option<u8>, Option<bool>, String)> {
    let func = if f == F_UNIFIED_BATTERY { 1 } else { 0 };
    let r = ch.call(idx, i, func, &[])?;
    let (pct, charging) = match f {
        F_UNIFIED_BATTERY => unified_status(&r),
        F_BATTERY_STATUS => battery_status(&r),
        _ => battery_voltage(&r),
    };
    let raw = format!("{f:04x}: {}", r[..8].iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join(" "));
    Some((pct, charging, raw))
}

/// 0x1004 get_status: [state of charge %, level flags, charging status, external power].
fn unified_status(r: &[u8]) -> (Option<u8>, Option<bool>) {
    let pct = if r[0] > 0 && r[0] <= 100 {
        Some(r[0])
    } else {
        // Devices without a percent report a level: full, good, low, critical.
        match r[1] {
            f if f & 8 != 0 => Some(90),
            f if f & 4 != 0 => Some(50),
            f if f & 2 != 0 => Some(20),
            f if f & 1 != 0 => Some(5),
            _ => None,
        }
    };
    // 0 discharging, 1 charging, 2 slow charging, 3 full (on the cable), 4 error. External
    // power (byte 3: 1 wired, 2 wireless) also counts as charging unless full: some
    // devices keep "discharging" in byte 2 for a moment after the cable goes in.
    let charging = match r[2] {
        1 | 2 => Some(true),
        3 => Some(false),
        0 => Some(r[3] != 0),
        _ => None,
    };
    (pct, charging)
}

/// 0x1000 GetBatteryLevelStatus: [level %, next level %, status].
fn battery_status(r: &[u8]) -> (Option<u8>, Option<bool>) {
    let pct = (r[0] > 0 && r[0] <= 100).then_some(r[0]);
    // 0 discharging, 1 recharging, 2 almost full, 3 full, 4 slow recharge, 5+ errors.
    let charging = match r[2] {
        0 => Some(false),
        1 | 2 | 4 => Some(true),
        3 => Some(false),
        _ => None,
    };
    (pct, charging)
}

/// 0x1001 GetBatteryVoltage: [mV hi, mV lo, flags]; percent from a Li-ion curve.
fn battery_voltage(r: &[u8]) -> (Option<u8>, Option<bool>) {
    let mv = u16::from_be_bytes([r[0], r[1]]);
    let charging = Some(r[2] & 0x80 != 0);
    (volts_to_pct(mv), charging)
}

/// Single-cell Li-ion discharge curve (mV, %), linear between points.
fn volts_to_pct(mv: u16) -> Option<u8> {
    const CURVE: [(u16, u8); 11] = [
        (4150, 100), (4050, 90), (3970, 80), (3900, 70), (3840, 60),
        (3790, 50), (3750, 40), (3720, 30), (3690, 20), (3610, 10), (3450, 0),
    ];
    if !(3000..=4400).contains(&mv) {
        return None;
    }
    if mv >= CURVE[0].0 {
        return Some(100);
    }
    for w in CURVE.windows(2) {
        let ((hv, hp), (lv, lp)) = (w[0], w[1]);
        if mv >= lv {
            let t = f32::from(mv - lv) / f32::from(hv - lv);
            return Some((f32::from(lp) + t * f32::from(hp - lp)).round() as u8);
        }
    }
    Some(0)
}

/// HID++ 2.0 device type (feature 0x0005 function 2) to an icon kind.
fn kind_from_type(t: u8) -> Kind {
    match t {
        0 | 2 => Kind::Keyboard,
        3..=5 => Kind::Mouse,
        6 => Kind::Pen,
        8 => Kind::Headset,
        10..=12 | 17 | 18 => Kind::Gamepad,
        14 => Kind::Speaker,
        _ => Kind::Other,
    }
}

// ---------------------------------------------------------------------------------------------
// HID channel
// ---------------------------------------------------------------------------------------------

/// An open HID++ long-report collection.
struct Channel {
    h: HANDLE,
    ev: HANDLE,
    /// Lowercase interface path (cache key).
    group: String,
    receiver: bool,
    container: Option<u128>,
}

impl Drop for Channel {
    fn drop(&mut self) {
        // SAFETY: both handles were opened by `open` and are closed once, here.
        unsafe {
            CloseHandle(self.h);
            CloseHandle(self.ev);
        }
    }
}

impl Channel {
    /// One request, its reply's 16 parameter bytes. `None` on an error reply or timeout.
    fn call(&self, idx: u8, feat: u8, func: u8, params: &[u8]) -> Option<[u8; 16]> {
        let mut req = [0u8; LONG_LEN];
        req[0] = LONG;
        req[1] = idx;
        req[2] = feat;
        req[3] = (func << 4) | SWID;
        let n = params.len().min(16);
        req[4..4 + n].copy_from_slice(&params[..n]);
        if !self.write(&req) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(REPLY_MS);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            let mut buf = [0u8; LONG_LEN];
            if !self.read(&mut buf, left) {
                return None;
            }
            if buf[1] != idx {
                continue;
            }
            match reply(&buf, feat, func) {
                Reply::Ok(p) => return Some(p),
                Reply::Err => return None,
                Reply::Other => continue,
            }
        }
    }

    /// Write one report (bounded wait).
    fn write(&self, buf: &[u8; LONG_LEN]) -> bool {
        // SAFETY: zeroed OVERLAPPED is valid; the event handle is ours.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.ev;
        let mut done: u32 = 0;
        // SAFETY: `buf` and `ov` stay alive until the write completes or is cancelled in `finish`.
        let ok = unsafe { WriteFile(self.h, buf.as_ptr(), LONG_LEN as u32, null_mut(), &mut ov) };
        if ok == 0 && !pending() {
            return false;
        }
        self.finish(&mut ov, &mut done, Duration::from_millis(REPLY_MS))
    }

    fn read(&self, buf: &mut [u8; LONG_LEN], wait: Duration) -> bool {
        // SAFETY: as in `io`.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = self.ev;
        let mut done: u32 = 0;
        // SAFETY: `buf` and `ov` outlive the operation (finish waits or cancels).
        let ok = unsafe { ReadFile(self.h, buf.as_mut_ptr(), LONG_LEN as u32, null_mut(), &mut ov) };
        if ok == 0 && !pending() {
            return false;
        }
        self.finish(&mut ov, &mut done, wait) && done as usize >= 7
    }

    /// Wait for a pending operation; cancel it (and wait for the cancel) on timeout, so the
    /// buffer is never written after we return.
    fn finish(&self, ov: &mut OVERLAPPED, done: &mut u32, wait: Duration) -> bool {
        let ms = wait.as_millis().clamp(1, 5000) as u32;
        // SAFETY: `ev` is a valid event; `ov` is the pending operation's OVERLAPPED.
        unsafe {
            if WaitForSingleObject(self.ev, ms) == WAIT_OBJECT_0 {
                return GetOverlappedResult(self.h, ov, done, 0) != 0;
            }
            CancelIoEx(self.h, ov);
            GetOverlappedResult(self.h, ov, done, 1);
        }
        false
    }
}

/// The last call returned ERROR_IO_PENDING (the overlapped operation is running).
fn pending() -> bool {
    // SAFETY: plain thread-local error read.
    unsafe { windows_sys::Win32::Foundation::GetLastError() == windows_sys::Win32::Foundation::ERROR_IO_PENDING }
}

enum Reply {
    Ok([u8; 16]),
    Err,
    /// A notification or someone else's reply.
    Other,
}

/// Classify a report against the request (feature index, function).
fn reply(buf: &[u8; LONG_LEN], feat: u8, func: u8) -> Reply {
    let fs = (func << 4) | SWID;
    match buf[0] {
        LONG if buf[2] == feat && buf[3] == fs => {
            let mut p = [0u8; 16];
            p.copy_from_slice(&buf[4..20]);
            Reply::Ok(p)
        }
        // HID++ 2.0 error: [0x11, idx, 0xFF, feat, func|swid, code].
        LONG if buf[2] == 0xFF && buf[3] == feat && buf[4] == fs => Reply::Err,
        // HID++ 1.0 error (receiver: device not connected): [0x10, idx, 0x8F, feat, func|swid, code].
        SHORT if buf[2] == 0x8F && buf[3] == feat && buf[4] == fs => Reply::Err,
        _ => Reply::Other,
    }
}

/// Every Logitech HID++ long collection on the system, opened.
fn channels() -> Vec<Channel> {
    let mut out: Vec<Channel> = Vec::new();
    for path in hid_paths() {
        let low = path.to_lowercase();
        if !is_logitech(&low) {
            continue;
        }
        if let Some(ch) = open(&path, &low) {
            out.push(ch);
        }
    }
    out
}

/// Opens the collection when it is a HID++ long collection (usage page 0xFF00 / 0xFF43,
/// 20-byte reports).
fn open(path: &str, low: &str) -> Option<Channel> {
    let w = crate::util::wide(path);
    // SAFETY: `w` is NUL-terminated; no security attributes or template.
    let h = unsafe {
        CreateFileW(
            w.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return None;
    }
    let caps = caps(h);
    let ok = caps.is_some_and(|c| {
        (c.UsagePage == 0xFF00 || c.UsagePage == 0xFF43) && c.OutputReportByteLength as usize == LONG_LEN && c.InputReportByteLength as usize == LONG_LEN
    });
    if !ok {
        // SAFETY: opened above.
        unsafe { CloseHandle(h) };
        return None;
    }
    // USB (receiver) paths carry `vid_046d`; Bluetooth ones `vid&02046d` / `vid&0002046d`.
    let receiver = low.contains("vid_046d");
    // SAFETY: manual-reset event, unnamed.
    let ev = unsafe { CreateEventW(null(), 1, 0, null()) };
    if ev.is_null() {
        // SAFETY: opened above.
        unsafe { CloseHandle(h) };
        return None;
    }
    Some(Channel { h, ev, group: low.to_string(), receiver, container: interface_container(&w) })
}

fn caps(h: HANDLE) -> Option<HIDP_CAPS> {
    let mut pp = 0isize;
    // SAFETY: `h` is an open HID handle; `pp` receives the preparsed data, freed below.
    if unsafe { HidD_GetPreparsedData(h, &mut pp) } == 0 {
        return None;
    }
    // SAFETY: zeroed HIDP_CAPS is valid; `pp` is valid until freed.
    let mut c: HIDP_CAPS = unsafe { std::mem::zeroed() };
    let st = unsafe { HidP_GetCaps(pp, &mut c) };
    // SAFETY: frees what HidD_GetPreparsedData returned.
    unsafe { HidD_FreePreparsedData(pp) };
    (st >= 0).then_some(c)
}

/// A Logitech HID path: `vid_046d` (USB), or a Bluetooth `vid&<source>046d`.
fn is_logitech(low: &str) -> bool {
    if low.contains("vid_046d") {
        return true;
    }
    low.match_indices("vid&").any(|(i, _)| {
        let run: String = low[i + 4..].chars().take_while(|c| c.is_ascii_hexdigit()).collect();
        run.len() >= 6 && run.ends_with(VID_LOGITECH)
    })
}

/// Container id of the device node behind a HID interface.
fn interface_container(w: &[u16]) -> Option<u128> {
    let mut ty: u32 = 0;
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `w` is NUL-terminated; `buf`/`size` describe a valid buffer.
    let cr = unsafe { CM_Get_Device_Interface_PropertyW(w.as_ptr(), &DEVPKEY_Device_InstanceId, &mut ty, buf.as_mut_ptr() as *mut u8, &mut size, 0) };
    if cr != CR_SUCCESS || ty != DEVPROP_TYPE_STRING {
        return None;
    }
    super::bluetooth::container_of_instance(&buf)
}

/// Present HID interface paths.
fn hid_paths() -> Vec<String> {
    for _ in 0..2 {
        let mut len: u32 = 0;
        // SAFETY: valid GUID pointer and out pointer.
        if unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &GUID_DEVINTERFACE_HID, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } != CR_SUCCESS
            || len == 0
            || len > 1 << 20
        {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` units.
        let cr = unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_HID, null(), buf.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
        if cr == CR_SUCCESS {
            return buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(from_wide).collect();
        }
        if cr != CR_BUFFER_SMALL {
            break;
        }
    }
    Vec::new()
}

/// For the debug report: every Logitech HID collection and what it is.
pub fn report(o: &mut String) {
    use std::fmt::Write;
    for path in hid_paths() {
        let low = path.to_lowercase();
        if !is_logitech(&low) {
            continue;
        }
        let w = crate::util::wide(&path);
        // SAFETY: as in `open`, but no access rights: enough for the caps of any collection.
        let h = unsafe { CreateFileW(w.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
        let c = if h == INVALID_HANDLE_VALUE || h.is_null() { None } else { caps(h) };
        if !(h == INVALID_HANDLE_VALUE || h.is_null()) {
            // SAFETY: opened above.
            unsafe { CloseHandle(h) };
        }
        let _ = match c {
            Some(c) => writeln!(o, "{path}\n    usage page 0x{:04x} usage 0x{:04x} in {} out {}", c.UsagePage, c.Usage, c.InputReportByteLength, c.OutputReportByteLength),
            None => writeln!(o, "{path}\n    (could not open)"),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A level from the last run shows until the device answers (a sleeping mouse); once it
    /// answers, its live level replaces the kept one. No hardware is read, so a real mouse
    /// nearby cannot change the result.
    #[test]
    fn seeded_level_is_kept() {
        let mut l = Logi::default();
        l.seed(vec![LogiDev { name: "MX Master 4".into(), kind: Kind::Mouse, battery: Some(80), receiver: true, ..Default::default() }]);
        let got: Vec<LogiDev> = l.with_kept(Vec::new()).into_iter().filter(|d| d.name == "MX Master 4").collect();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].battery, Some(80));
        let live = LogiDev { key: "usb#1".into(), name: "MX Master 4".into(), kind: Kind::Mouse, battery: Some(77), receiver: true, ..Default::default() };
        let got: Vec<LogiDev> = l.with_kept(vec![live]).into_iter().filter(|d| d.name == "MX Master 4").collect();
        assert_eq!(got.len(), 1, "the live answer replaces the kept level, not beside it");
        assert_eq!(got[0].battery, Some(77));
    }

    #[test]
    fn unified() {
        assert_eq!(unified_status(&[55, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), (Some(55), Some(false)));
        assert_eq!(unified_status(&[0, 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), (Some(20), Some(true)));
        // Cable in, byte 2 still "discharging": external power counts.
        assert_eq!(unified_status(&[80, 8, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), (Some(80), Some(true)));
    }

    #[test]
    fn status() {
        assert_eq!(battery_status(&[70, 50, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), (Some(70), Some(true)));
    }

    #[test]
    fn voltage() {
        assert_eq!(volts_to_pct(4200), Some(100));
        assert_eq!(volts_to_pct(3790), Some(50));
        assert_eq!(volts_to_pct(3400), Some(0));
        assert_eq!(volts_to_pct(0), None);
    }

    #[test]
    fn replies() {
        let mut ok = [0u8; LONG_LEN];
        ok[..6].copy_from_slice(&[LONG, 1, 5, 0x1E, 9, 0]);
        assert!(matches!(reply(&ok, 5, 1), Reply::Ok(p) if p[0] == 9));
        let mut err = [0u8; LONG_LEN];
        err[..6].copy_from_slice(&[LONG, 1, 0xFF, 5, 0x1E, 2]);
        assert!(matches!(reply(&err, 5, 1), Reply::Err));
        let mut other = [0u8; LONG_LEN];
        other[..4].copy_from_slice(&[LONG, 1, 5, 0x01]);
        assert!(matches!(reply(&other, 5, 1), Reply::Other));
    }

    #[test]
    fn logitech_paths() {
        assert!(is_logitech(r"\\?\hid#vid_046d&pid_c548&mi_02&col02#7&1a2b&0&0001#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(is_logitech(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d_pid&b034_rev&0003_d2c1b3a4e5f6&col04#a&1&0&0003#{4d1e55b2-f16f-11cf-88cb-001111000030}"));
        assert!(is_logitech(r"\\?\hid#{00001124-0000-1000-8000-00805f9b34fb}_vid&0002046d_pid&b01e&col03#8&2&0&0002#{4d1e55b2}"));
        assert!(!is_logitech(r"\\?\hid#vid_045e&pid_0b13&col01#x"));
        assert!(!is_logitech(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02045e_pid&0b13"));
    }

    /// Never hangs: with no Logitech device the read is empty and quick.
    #[test]
    fn read_is_bounded() {
        let t = Instant::now();
        let list = Logi::default().read();
        println!("logitech: {} device(s) in {} ms", list.len(), t.elapsed().as_millis());
        assert!(t.elapsed() < Duration::from_secs(5));
    }
}
