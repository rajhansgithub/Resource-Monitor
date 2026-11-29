//! Earbuds and headsets: get the battery level back without the "mic mode" switch.
//!
//! Windows reads a Classic headset's battery over its Hands-Free (HFP) service. People
//! turn Hands-Free off because Windows then flips the audio to the low-quality call mode
//! whenever an app opens the headset mic. The fix keeps both:
//! 1. Hands-Free service on (`BluetoothSetServiceState`), so the level comes back.
//! 2. The headset's microphone endpoint disabled, plus the separate Hands-Free speaker
//!    endpoint on PCs that still have one. No app can open the Bluetooth mic, so audio
//!    never leaves music (A2DP) mode. This is what Sound settings > Disable does; done
//!    here through the same `IPolicyConfig::SetEndpointVisibility` call it uses.
//!
//! "Mic back on" re-enables those endpoints. Step 1 may need admin rights: the caller then
//! runs `ResourceMonitor.exe --bt-fix ...` elevated, which calls [`fix`] there.

use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HRESULT, PCWSTR};
use windows::Win32::Media::Audio::{
    eCapture, eRender, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_DISABLED,
    DEVICE_STATE_NOTPRESENT, DEVICE_STATE_UNPLUGGED, DEVICE_STATEMASK_ALL,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// One audio endpoint of a Bluetooth audio device.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub id: String,
    pub name: String,
    pub capture: bool,
    pub state: u32,
    pub form_factor: Option<u32>,
    /// The KS filter path behind it (`...bthhfenum#...` for Hands-Free), when Windows stores it.
    pub filter: String,
    pub container: Option<u128>,
}

impl Endpoint {
    pub fn disabled(&self) -> bool {
        self.state == DEVICE_STATE_DISABLED.0
    }

    /// The profile behind it is not connected right now.
    fn unplugged(&self) -> bool {
        self.state == DEVICE_STATE_UNPLUGGED.0
    }

    /// Belongs to the Hands-Free service.
    fn hands_free(&self) -> bool {
        self.capture || self.filter.to_lowercase().contains("bthhfenum")
    }
}

/// PKEY_Device_ContainerId.
const PK_CONTAINER: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };
/// PKEY_Device_FriendlyName.
const PK_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
/// PKEY_AudioEndpoint_FormFactor (3 headphones, 5 headset).
const PK_FORM: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 0 };
/// The endpoint's KS filter device interface path.
const PK_FILTER: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x233164c8_1b2c_4c7d_bc68_b671687a2567), pid: 1 };
const FORM_HEADSET: u32 = 5;

/// COM for the calling thread (multithreaded; harmless when already initialised).
fn com() {
    // SAFETY: plain per-thread initialisation; a second call just returns S_FALSE / RPC_E_CHANGED_MODE.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
}

/// Every render and capture endpoint (any state) with its container id.
pub fn endpoints() -> Vec<Endpoint> {
    com();
    let mut out = Vec::new();
    // SAFETY: standard COM calls on interfaces we own; every result is checked.
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return out };
        for (flow, capture) in [(eRender, false), (eCapture, true)] {
            let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE(DEVICE_STATEMASK_ALL)) else { continue };
            let n = col.GetCount().unwrap_or(0);
            for i in 0..n {
                let Ok(dev) = col.Item(i) else { continue };
                let Ok(pid) = dev.GetId() else { continue };
                let id = pid.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(pid.0 as *const _));
                let state = dev.GetState().map_or(0, |s| s.0);
                let Ok(ps) = dev.OpenPropertyStore(STGM_READ) else { continue };
                let text = |k: &PROPERTYKEY| ps.GetValue(k).map(|v| v.to_string()).unwrap_or_default();
                let form_factor = ps.GetValue(&PK_FORM).ok().and_then(|v| u32::try_from(&v).ok());
                out.push(Endpoint {
                    id,
                    name: text(&PK_NAME),
                    capture,
                    state,
                    form_factor,
                    filter: text(&PK_FILTER),
                    container: parse_guid(&text(&PK_CONTAINER)),
                });
            }
        }
    }
    out
}

/// "{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}" to the u128 layout `bluetooth` uses.
pub fn parse_guid(s: &str) -> Option<u128> {
    let h: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    (h.len() == 32).then(|| u128::from_str_radix(&h, 16).ok()).flatten()
}

/// The endpoints the fix turns off for one device: its microphones, and a Hands-Free
/// speaker only when the device also has another (music) speaker endpoint. A PC with
/// Windows 11's single combined endpoint keeps it; disabling the mic is enough there.
pub fn hands_free_endpoints(all: &[Endpoint], container: u128) -> Vec<Endpoint> {
    // Stale endpoints of an earlier pairing (not present) are left alone.
    let mine: Vec<&Endpoint> = all.iter().filter(|e| e.container == Some(container) && e.state != DEVICE_STATE_NOTPRESENT.0).collect();
    let renders: Vec<&&Endpoint> = mine.iter().filter(|e| !e.capture).collect();
    let hf_render = |e: &Endpoint| !e.capture && (e.hands_free() || e.form_factor == Some(FORM_HEADSET));
    let music = renders.iter().filter(|e| !hf_render(e)).count();
    mine.iter()
        .filter(|e| e.capture || (music > 0 && renders.len() > 1 && hf_render(e)))
        .map(|e| (*e).clone())
        .collect()
}

/// The device's mic is off: it has Hands-Free endpoints and every one is disabled.
pub fn mic_off(all: &[Endpoint], container: u128) -> bool {
    let hf = hands_free_endpoints(all, container);
    hf.iter().any(|e| e.capture) && hf.iter().all(Endpoint::disabled)
}

/// Hands-Free is installed but not connected: every Hands-Free endpoint is unplugged.
/// While the music endpoint plays, this means Windows never set up the Hands-Free link
/// (common right after the service was turned back on), so no level arrives.
pub fn hands_free_idle(all: &[Endpoint], container: u128) -> bool {
    let hf = hands_free_endpoints(all, container);
    hf.iter().any(|e| e.capture) && hf.iter().all(Endpoint::unplugged)
}

/// What a fix attempt ended with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FixResult {
    Done,
    /// Needs admin rights (run elevated and try again).
    NeedsAdmin,
    /// Hands-Free came on, but no mic endpoint appeared in time (try again in a moment).
    NoEndpoint,
    Failed,
}

impl FixResult {
    pub fn code(self) -> u32 {
        match self {
            FixResult::Done => 0,
            FixResult::NeedsAdmin => 5,
            FixResult::NoEndpoint => 2,
            FixResult::Failed => 1,
        }
    }

    pub fn from_code(c: u32) -> Self {
        match c {
            0 => FixResult::Done,
            5 => FixResult::NeedsAdmin,
            2 => FixResult::NoEndpoint,
            _ => FixResult::Failed,
        }
    }
}

/// `mic_on == false`: Hands-Free on (battery), mic off. `mic_on == true`: the mic back on.
/// Blocking (up to ~20 s while Windows installs the Hands-Free endpoints): call off the UI thread.
pub fn fix(addr: u64, container: u128, mic_on: bool) -> FixResult {
    if !mic_on {
        // Installed but never connected: turning the service off and on makes Windows
        // set the Hands-Free link up again (what a manual disconnect / connect does).
        if hands_free_idle(&endpoints(), container) {
            match set_hands_free(addr, false) {
                0 => std::thread::sleep(Duration::from_millis(1500)),
                5 => return FixResult::NeedsAdmin,
                e => crate::util::diag(&format!("bluetooth fix: Hands-Free off (to reconnect) failed, error {e}")),
            }
        }
        match set_hands_free(addr, true) {
            0 => {}
            5 => return FixResult::NeedsAdmin,
            e => crate::util::diag(&format!("bluetooth fix: enabling Hands-Free failed, error {e}")),
        }
    }
    // Windows adds the Hands-Free endpoints, then connects them, a few seconds after the
    // service comes on. Wait for a connected (or already disabled) mic.
    let t0 = Instant::now();
    let eps = loop {
        let eps = hands_free_endpoints(&endpoints(), container);
        let up = eps.iter().any(|e| e.capture && (e.state == DEVICE_STATE_ACTIVE.0 || e.disabled()));
        if up || mic_on || t0.elapsed() > Duration::from_secs(20) {
            break eps;
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    if eps.is_empty() {
        return if mic_on { FixResult::Done } else { FixResult::NoEndpoint };
    }
    // Never connected: still turn the mic off (so call mode can't start later), but say so.
    let idle = !mic_on && eps.iter().all(Endpoint::unplugged);
    let mut result = FixResult::Done;
    for e in &eps {
        if e.disabled() == !mic_on {
            continue;
        }
        let hr = set_visible(&e.id, mic_on);
        if hr.is_err() {
            crate::util::diag(&format!("bluetooth fix: SetEndpointVisibility({}, {mic_on}) = 0x{:08x}", e.name, hr.0 as u32));
            result = if hr == windows::Win32::Foundation::E_ACCESSDENIED { FixResult::NeedsAdmin } else { FixResult::Failed };
        }
    }
    if result == FixResult::Done && idle {
        return FixResult::NoEndpoint;
    }
    result
}

/// Runs [`fix`] in an elevated copy of the app (one UAC prompt) and waits for it.
/// `None` when the prompt was declined.
pub fn run_fix_elevated(addr: u64, container: u128, mic_on: bool) -> Option<FixResult> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let exe = std::env::current_exe().ok()?;
    let wide = |s: &str| crate::util::wide(s);
    let (exe, args, verb) = (wide(&exe.to_string_lossy()), wide(&fix_args(addr, container, mic_on)), wide("runas"));
    // SAFETY: zeroed plain struct; every pointer outlives the call.
    let mut sei: SHELLEXECUTEINFOW = unsafe { std::mem::zeroed() };
    sei.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
    sei.fMask = SEE_MASK_NOCLOSEPROCESS;
    sei.lpVerb = verb.as_ptr();
    sei.lpFile = exe.as_ptr();
    sei.lpParameters = args.as_ptr();
    sei.nShow = 0;
    // SAFETY: sei filled above.
    if unsafe { ShellExecuteExW(&mut sei) } == 0 || sei.hProcess.is_null() {
        return None;
    }
    let mut code = 1u32;
    // SAFETY: process handle we own; the fix itself caps its wait at ~20 s.
    unsafe {
        WaitForSingleObject(sei.hProcess, 60_000);
        GetExitCodeProcess(sei.hProcess, &mut code);
        CloseHandle(sei.hProcess);
    }
    Some(FixResult::from_code(code))
}

/// Command line of the elevated fix: `--bt-fix <address hex> <container hex> <mic-on|mic-off>`.
pub fn fix_args(addr: u64, container: u128, mic_on: bool) -> String {
    format!("--bt-fix {addr:012x} {container:032x} {}", if mic_on { "mic-on" } else { "mic-off" })
}

/// Parses [`fix_args`] (after `--bt-fix`).
pub fn parse_fix_args(a: &[String]) -> Option<(u64, u128, bool)> {
    let addr = u64::from_str_radix(a.first()?, 16).ok()?;
    let cid = u128::from_str_radix(a.get(1)?, 16).ok()?;
    let mic_on = match a.get(2)?.as_str() {
        "mic-on" => true,
        "mic-off" => false,
        _ => return None,
    };
    Some((addr, cid, mic_on))
}

/// Turns a Classic device's Hands-Free service on or off. A Win32 error code (0 = done).
pub fn set_hands_free(addr: u64, on: bool) -> u32 {
    use windows_sys::Win32::Devices::Bluetooth::{
        BluetoothGetDeviceInfo, BluetoothSetServiceState, BLUETOOTH_DEVICE_INFO, BLUETOOTH_SERVICE_DISABLE,
        BLUETOOTH_SERVICE_ENABLE,
    };
    // SAFETY: plain C struct; zero is valid before dwSize is set.
    let mut info: BLUETOOTH_DEVICE_INFO = unsafe { std::mem::zeroed() };
    info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
    info.Address.Anonymous.ullLong = addr;
    // SAFETY: `info` is sized and carries the address; null radio = any local radio.
    let err = unsafe { BluetoothGetDeviceInfo(std::ptr::null_mut(), &mut info) };
    if err != 0 {
        return err;
    }
    let svc = windows_sys::core::GUID::from_u128(super::bluetooth::uuid(super::bluetooth::SVC_HANDS_FREE));
    let flag = if on { BLUETOOTH_SERVICE_ENABLE } else { BLUETOOTH_SERVICE_DISABLE };
    // SAFETY: `info` and `svc` are valid for the call.
    unsafe { BluetoothSetServiceState(std::ptr::null_mut(), &info, &svc, flag) }
}

/// `IPolicyConfig::SetEndpointVisibility`: what Sound settings' Disable / Enable calls.
/// Undocumented but stable since Windows 7 (used by EarTrumpet, SoundSwitch and others).
fn set_visible(id: &str, visible: bool) -> HRESULT {
    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
    const IID_POLICY_CONFIG: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
    /// Vtable slot: IUnknown (3), GetMixFormat .. SetDefaultEndpoint (11), then this.
    const SLOT_SET_ENDPOINT_VISIBILITY: usize = 14;
    type SetVis = unsafe extern "system" fn(*mut core::ffi::c_void, PCWSTR, i32) -> HRESULT;
    com();
    let w: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: CoCreateInstance gives an IUnknown we own; QueryInterface for the policy
    // interface returns an AddRef'd pointer we release; the call goes through its vtable at
    // the documented-by-use slot with a NUL-terminated id.
    unsafe {
        let unk: windows::core::IUnknown = match CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) {
            Ok(u) => u,
            Err(e) => return e.code(),
        };
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        let hr = unk.query(&IID_POLICY_CONFIG, &mut p);
        if hr.is_err() || p.is_null() {
            return hr;
        }
        let vtbl = *(p as *const *const usize);
        let f: SetVis = std::mem::transmute(*vtbl.add(SLOT_SET_ENDPOINT_VISIBILITY));
        let hr = f(p, PCWSTR(w.as_ptr()), i32::from(visible));
        // Release (slot 2).
        let release: unsafe extern "system" fn(*mut core::ffi::c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        release(p);
        hr
    }
}

/// For the debug report: every audio endpoint with a container id.
pub fn report(o: &mut String, containers: &[u128]) {
    use std::fmt::Write;
    let all = endpoints();
    let _ = writeln!(o, "{} endpoint(s) in total", all.len());
    for e in &all {
        let mine = e.container.is_some_and(|c| containers.contains(&c));
        if !mine {
            continue;
        }
        let _ = writeln!(
            o,
            "{} | {} | state {} | form factor {:?} | container {} | filter {} | {}",
            if e.capture { "capture" } else { "render " },
            e.name,
            e.state,
            e.form_factor,
            e.container.map(|c| format!("{c:032x}")).unwrap_or_default(),
            e.filter,
            e.id
        );
    }
    for c in containers {
        let hf = hands_free_endpoints(&all, *c);
        if !hf.is_empty() {
            let _ = writeln!(o, "container {c:032x}: fix would switch {} endpoint(s): {}", hf.len(), hf.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ep(name: &str, capture: bool, ff: u32, filter: &str) -> Endpoint {
        Endpoint { id: name.into(), name: name.into(), capture, state: 1, form_factor: Some(ff), filter: filter.into(), container: Some(7) }
    }

    #[test]
    fn guid_parse() {
        assert_eq!(parse_guid("{8c7ed206-3f8a-4827-b3ab-ae9e1faefc6c}"), Some(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c));
        assert_eq!(parse_guid(""), None);
    }

    /// Classic split endpoints: the mic and the Hands-Free speaker go, music stays.
    #[test]
    fn split_endpoints() {
        let all = vec![
            ep("Headphones (WF-C510 Stereo)", false, 3, r"{2}.\\?\bthenum#{0000110b}"),
            ep("Headset (WF-C510 Hands-Free)", false, 5, r"{2}.\\?\bthhfenum#bthhfpaudio"),
            ep("Headset Microphone (WF-C510 Hands-Free)", true, 5, r"{2}.\\?\bthhfenum#bthhfpaudio"),
        ];
        let hf: Vec<String> = hands_free_endpoints(&all, 7).into_iter().map(|e| e.name).collect();
        assert_eq!(hf, vec!["Headset (WF-C510 Hands-Free)", "Headset Microphone (WF-C510 Hands-Free)"]);
    }

    /// Windows 11 combined endpoint: only the mic goes; the one speaker endpoint stays.
    #[test]
    fn unified_endpoint() {
        let all = vec![ep("Headphones (WF-C510)", false, 5, r"{2}.\\?\bthhfenum#x"), ep("Headset (WF-C510)", true, 5, "")];
        let hf: Vec<String> = hands_free_endpoints(&all, 7).into_iter().map(|e| e.name).collect();
        assert_eq!(hf, vec!["Headset (WF-C510)"]);
        assert!(!mic_off(&all, 7));
        let mut off = all.clone();
        off[1].state = DEVICE_STATE_DISABLED.0;
        assert!(mic_off(&off, 7));
    }

    #[test]
    fn args_round_trip() {
        let a: Vec<String> = fix_args(0xa4c3f0112233, 0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c, false).split(' ').skip(1).map(String::from).collect();
        assert_eq!(parse_fix_args(&a), Some((0xa4c3f0112233, 0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c, false)));
    }

    /// Real WF-C510 layout (probe 2026-11-28): music active, Hands-Free speaker + mic unplugged.
    #[test]
    fn idle_hands_free() {
        let mut all = vec![
            ep("Headphones (WF-C510)", false, 3, r"{2}.\\?\bthenum#{0000110b}"),
            ep("Headset (WF-C510 Hands-Free)", false, 5, r"{2}.\\?\bthhfenum#bthhfpaudio"),
            ep("Headset (WF-C510 Hands-Free)", true, 5, r"{2}.\\?\bthhfenum#bthhfpaudio"),
            ep("Headphones (WF-C510) old", false, 3, ""),
        ];
        all[1].state = 8;
        all[2].state = 8;
        all[3].state = 4;
        assert!(hands_free_idle(&all, 7));
        assert_eq!(hands_free_endpoints(&all, 7).len(), 2);
        all[2].state = 1;
        assert!(!hands_free_idle(&all, 7));
    }

    #[test]
    fn codes() {
        for r in [FixResult::Done, FixResult::NeedsAdmin, FixResult::NoEndpoint, FixResult::Failed] {
            assert_eq!(FixResult::from_code(r.code()), r);
        }
    }
}
