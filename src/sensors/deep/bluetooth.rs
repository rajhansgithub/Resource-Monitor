//! Paired Bluetooth devices (Classic + LE): name, kind, connected state, battery, last seen.
//!
//! Sources, all user-mode and admin-free:
//! * Device Query (`DevGetObjects`, association endpoints) filtered to paired devices: name,
//!   connected flag, protocol (Classic / LE), container id, Class of Device, LE appearance and
//!   the last-seen time. A Classic and an LE endpoint of one dual-mode device share a
//!   container id and are merged into one [`BtDevice`].
//! * Battery: the `{104EA319-...} 2` device property Windows Settings shows. Classic
//!   headsets keep it on the "Hands-Free AG" child node (`BTHENUM`), BLE devices on the
//!   `BTHLE\Dev_...` node. Found with one Device Query over every device node that has the
//!   property (the enumerator scan is a fallback), joined by container id, else by the
//!   Bluetooth address in the instance id.
//! * [`debug_report`] dumps everything the reader sees, for finding why a level is missing.
//!
//! `read()` is a one-shot read (a few ms, no polling inside). It still waits on Device
//! Query, so it never runs on the sensor beat: [`BtReader`] runs it on a thread of its own
//! every ~30 s. It never panics: every failure just leaves a field empty.
#![allow(dead_code)]

use crate::util::{from_wide, wide};
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Condvar, Mutex};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_DevNode_Property_Keys, CM_Get_Device_ID_ListW,
    CM_Get_Device_ID_List_SizeW,
    CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR, CM_GETIDLIST_FILTER_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Devices::DeviceQuery::{
    DevFreeObjects, DevGetObjects, DevObjectTypeAEP, DevObjectTypeDevice,
    DevQueryFlagAllProperties, DevQueryFlagNone, DEVPROP_FILTER_EXPRESSION, DEVPROP_OPERATOR_EQUALS,
    DEVPROP_OPERATOR_EXISTS, DEVPROP_OPERATOR_OR_CLOSE, DEVPROP_OPERATOR_OR_OPEN, DEV_OBJECT,
    DEV_OBJECT_TYPE,
};
use windows_sys::Win32::Devices::Properties::{
    DEVPKEY_Device_ContainerId, DEVPROPCOMPKEY, DEVPROPERTY, DEVPROPKEY, DEVPROP_STORE_SYSTEM,
    DEVPROP_TRUE, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_FILETIME,
    DEVPROP_TYPEMOD_LIST, DEVPROP_TYPE_EMPTY, DEVPROP_TYPE_GUID, DEVPROP_TYPE_INT16,
    DEVPROP_TYPE_INT32, DEVPROP_TYPE_INT64, DEVPROP_TYPE_SBYTE, DEVPROP_TYPE_STRING,
    DEVPROP_TYPE_UINT16, DEVPROP_TYPE_UINT32, DEVPROP_TYPE_UINT64,
};

/// What a device is, for choosing its icon. Declaration order is the list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Kind {
    Earbuds,
    Headphones,
    Headset,
    Speaker,
    Mouse,
    Keyboard,
    Gamepad,
    Pen,
    Phone,
    Watch,
    Computer,
    #[default]
    Other,
}

/// One paired Bluetooth device (one container; Classic and LE endpoints merged).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BtDevice {
    /// Container id as a lowercase "{guid}" string: stable key across reads.
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub connected: bool,
    /// Battery %, 0..=100, as Windows stores it (stale but kept while disconnected).
    pub battery: Option<u8>,
    /// Per-bud and case levels and charging: filled later by an optional helper module; always None here.
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    pub charging: Option<bool>,
    /// Left, case and right charging, each by its own flag (None = not said). With `levels_at`
    /// these are as last read, not now.
    pub parts: [Option<bool>; 3],
    /// Has a Bluetooth LE / Classic endpoint.
    pub le: bool,
    pub classic: bool,
    /// Last time Windows saw it, unix seconds.
    pub last_seen: Option<u64>,
    /// An audio device whose Hands-Free service is turned off: Windows gets Classic battery
    /// levels over Hands-Free, so it can't report one.
    pub hands_free_off: bool,
    /// Reached through a Logitech USB receiver (HID++), not over Bluetooth.
    pub receiver: bool,
    /// Classic Bluetooth address (for the Hands-Free fix).
    pub addr: Option<u64>,
    /// Hands-Free is on and every Hands-Free mic / speaker endpoint is disabled: the
    /// battery level comes through, audio stays in music mode.
    pub mic_off: bool,
    /// Hands-Free is on but never connected (its endpoints are all unplugged): no level
    /// until Windows sets the link up again.
    pub hands_free_idle: bool,
    /// Sony's own channel (its RFCOMM service id), for left / right / case levels.
    pub sony: Option<u128>,
    /// Not paired: heard nearby (its BLE advertisement carries levels; the helper module).
    pub nearby: bool,
    /// The levels shown are the last ones read (not live), at this time (unix seconds).
    pub levels_at: Option<u64>,
    /// The case level shown is the last one read, at this time (unix seconds): earbuds report
    /// the case only while a bud sits in it.
    pub case_at: Option<u64>,
}

// ---- property keys (from the Windows SDK headers: devpkey.h, devpropdef.h, BluetoothAEP) ----

const fn key(fmtid: u128, pid: u32) -> DEVPROPKEY {
    DEVPROPKEY { fmtid: GUID::from_u128(fmtid), pid }
}

/// PKEY_ItemNameDisplay (string).
const K_NAME: DEVPROPKEY = key(0xB725F130_47EF_101A_A5F1_02608C9EEBAC, 10);
/// System.Devices.Aep.IsPaired (bool).
const K_PAIRED: DEVPROPKEY = key(0xA35996AB_11CF_4935_8B61_A6761081ECDF, 16);
/// System.Devices.Aep.IsConnected (bool).
const K_CONNECTED: DEVPROPKEY = key(0xA35996AB_11CF_4935_8B61_A6761081ECDF, 7);
/// System.Devices.Aep.ProtocolId (GUID).
const K_PROTOCOL: DEVPROPKEY = key(0x3B2CE006_5E61_4FDE_BAB8_9B8AAC9B26DF, 5);
/// System.Devices.Aep.ContainerId (GUID).
const K_CONTAINER: DEVPROPKEY = key(0xE7C3FB29_CAA7_4F47_8C8B_BE59B330D4C5, 2);
/// System.Devices.Aep.Bluetooth.Cod.Major / .Minor (integers).
const K_COD_MAJOR: DEVPROPKEY = key(0x5FBD34CD_561A_412E_BA98_478A6B0FEF1D, 2);
const K_COD_MINOR: DEVPROPKEY = key(0x5FBD34CD_561A_412E_BA98_478A6B0FEF1D, 3);
/// System.Devices.Aep.Bluetooth.Le.Appearance (UINT16).
const K_APPEARANCE: DEVPROPKEY = key(0x995EF0B0_7EB3_4A8B_B9CE_068BB3F4AF69, 1);
/// System.Devices.Aep.Bluetooth.LastSeenTime (FILETIME).
const K_LAST_SEEN: DEVPROPKEY = key(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A, 12);
/// Battery percent on a device node (BYTE).
const K_BATTERY: DEVPROPKEY = key(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5, 2);

/// Every property requested from the association endpoints.
const REQUESTED: [DEVPROPKEY; 9] = [
    K_NAME,
    K_PAIRED,
    K_CONNECTED,
    K_PROTOCOL,
    K_CONTAINER,
    K_COD_MAJOR,
    K_COD_MINOR,
    K_APPEARANCE,
    K_LAST_SEEN,
];

/// Protocol ids of the two Bluetooth endpoint kinds.
const PROTO_CLASSIC: u128 = 0xE0CBF06C_CD8B_4647_BB8A_263B43F0F974;
const PROTO_LE: u128 = 0xBB7BB05E_5972_42B5_94FC_76EAA7084D49;

/// FILETIME ticks (100 ns) per second, and the FILETIME of the unix epoch in seconds.
const TICKS_PER_SEC: u64 = 10_000_000;
const UNIX_EPOCH_SECS: u64 = 11_644_473_600;
/// Battery values above this are "unknown" markers, not percentages.
const MAX_PCT: u8 = 100;
/// Upper bound on a device id list buffer, in UTF-16 units (a sanity guard, not a real limit).
const MAX_ID_LIST: u32 = 1 << 20;

/// Every paired Bluetooth device, connected first, then by kind, then by name.
/// Empty when Windows has no Bluetooth stack or the query fails.
pub fn read() -> Vec<BtDevice> {
    read_with(&mut super::logi::Logi::default())
}

/// [`read`] with a HID++ cache kept across reads (the reader thread's).
pub fn read_with(logi: &mut super::logi::Logi) -> Vec<BtDevice> {
    let mut lap = Laps::default();
    let aeps = endpoints();
    lap.mark("endpoints");
    let mut out = if aeps.is_empty() {
        Vec::new()
    } else {
        let nodes = battery_nodes();
        lap.mark("battery");
        let services = classic_services();
        lap.mark("services");
        merge(aeps, &Batteries::from_nodes(&nodes), &services)
    };
    mark_mic_off(&mut out);
    lap.mark("audio");
    merge_logi(&mut out, logi.read());
    lap.mark("logitech");
    sort(&mut out);
    lap.log();
    out
}

/// Stage times of one read, logged when the read was slow.
struct Laps {
    t: std::time::Instant,
    laps: Vec<(&'static str, u128)>,
}

impl Default for Laps {
    fn default() -> Self {
        Laps { t: std::time::Instant::now(), laps: Vec::new() }
    }
}

impl Laps {
    fn mark(&mut self, what: &'static str) {
        self.laps.push((what, self.t.elapsed().as_millis()));
        self.t = std::time::Instant::now();
    }

    fn log(&self) {
        let total: u128 = self.laps.iter().map(|x| x.1).sum();
        if total as f32 >= SLOW_READ_MS {
            let s: Vec<String> = self.laps.iter().map(|(w, ms)| format!("{w} {ms} ms")).collect();
            crate::util::diag(&format!("bluetooth read stages: {}", s.join(", ")));
        }
    }
}

/// Example devices for CI screenshots and the frame-time benchmark (`RESMON_BT_DEMO`):
/// the runners have no Bluetooth radio. Covers every layout case: per-bud earbuds, a low
/// device, one with no level, disconnected ones.
pub fn demo() -> Vec<BtDevice> {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let d = |name: &str, kind: Kind, connected: bool, battery: Option<u8>, ago_h: u64| BtDevice {
        id: format!("{{demo-{}}}", name.to_lowercase().replace(' ', "-")),
        name: name.into(),
        kind,
        connected,
        battery,
        le: true,
        last_seen: (!connected).then(|| now.saturating_sub(ago_h * 3600)),
        ..Default::default()
    };
    let mut buds = d("AirPods Pro", Kind::Earbuds, true, Some(80), 0);
    (buds.left, buds.right, buds.case, buds.charging) = (Some(90), Some(80), Some(60), Some(true));
    buds.parts = [Some(true), Some(true), Some(false)];
    let mut pad = d("DualSense", Kind::Gamepad, true, Some(75), 0);
    pad.charging = Some(true);
    vec![
        buds,
        d("MX Master 3S", Kind::Mouse, true, Some(55), 0),
        d("Keychron K3", Kind::Keyboard, true, Some(12), 0),
        pad,
        d("Surface Pen", Kind::Pen, true, Some(40), 0),
        d("Pixel 9", Kind::Phone, true, None, 0),
        d("WF-1000XM5", Kind::Earbuds, false, Some(70), 3),
        d("Xbox Wireless Controller", Kind::Gamepad, false, Some(50), 48),
        d("WH-1000XM4", Kind::Headphones, false, Some(40), 144),
        d("JBL Flip 6", Kind::Speaker, false, None, 216),
    ]
}

// ---------------------------------------------------------------------------------------------
// Association endpoints
// ---------------------------------------------------------------------------------------------

/// One Bluetooth association endpoint as Device Query returned it.
#[derive(Default)]
struct Aep {
    name: String,
    paired: Option<bool>,
    connected: bool,
    protocol: u128,
    container: Option<u128>,
    major: Option<u32>,
    minor: Option<u32>,
    appearance: Option<u16>,
    last_seen: Option<u64>,
    /// Remote Bluetooth address, from the endpoint id.
    addr: Option<u64>,
}

/// Paired Classic and LE endpoints.
///
/// The query always names the two Bluetooth protocol ids. Without them Device Query asks
/// every association-endpoint provider, network ones included (WSD, UPnP, DIAL, Wi-Fi
/// Direct, ...), and the synchronous call waits for their discovery: seconds on a
/// typical PC, which held the sensor thread in v2.22.0. Asks Windows to filter on
/// `IsPaired` too; if it rejects that, filters on protocol only and checks pairing here.
///
/// Even filtered, an enumeration waits for the Bluetooth providers to finish, which took
/// 30 s on a real PC (v2.23.1: Classic + LE radio, five paired devices). So the endpoints
/// are first fetched one by one by their ids (`DevGetObjectProperties`, no enumeration):
/// the ids are `Bluetooth#Bluetooth<local>-<remote>` / `BluetoothLE#BluetoothLE<local>-<remote>`,
/// the remote addresses come from the paired device nodes (`BTHENUM\DEV_<addr>`,
/// `BTHLE\DEV_<addr>`), the local one from the radio. The enumeration is the fallback.
fn endpoints() -> Vec<Aep> {
    let direct = direct_aeps();
    if !direct.is_empty() {
        return direct;
    }
    query_aeps(Filter::PairedBluetooth)
        .or_else(|| query_aeps(Filter::Bluetooth))
        .or_else(|| query_aeps(Filter::None))
        .unwrap_or_default()
}

/// Address of the local Bluetooth radio.
fn local_radio() -> Option<u64> {
    use windows_sys::Win32::Devices::Bluetooth::{
        BluetoothFindFirstRadio, BluetoothFindRadioClose, BluetoothGetRadioInfo, BLUETOOTH_FIND_RADIO_PARAMS,
        BLUETOOTH_RADIO_INFO,
    };
    let params = BLUETOOTH_FIND_RADIO_PARAMS { dwSize: std::mem::size_of::<BLUETOOTH_FIND_RADIO_PARAMS>() as u32 };
    let mut radio = null_mut();
    // SAFETY: sized params, valid out pointer.
    let find = unsafe { BluetoothFindFirstRadio(&params, &mut radio) };
    if find.is_null() {
        return None;
    }
    // SAFETY: zeroed plain struct, then sized.
    let mut info: BLUETOOTH_RADIO_INFO = unsafe { std::mem::zeroed() };
    info.dwSize = std::mem::size_of::<BLUETOOTH_RADIO_INFO>() as u32;
    // SAFETY: `radio` came from the find call; `info` is sized.
    let err = unsafe { BluetoothGetRadioInfo(radio, &mut info) };
    // SAFETY: closes what the find call opened, once each.
    unsafe {
        windows_sys::Win32::Foundation::CloseHandle(radio);
        BluetoothFindRadioClose(find);
    }
    // SAFETY: the union is always a valid u64.
    let a = unsafe { info.address.Anonymous.ullLong } & 0xFFFF_FFFF_FFFF;
    (err == 0 && a != 0).then_some(a)
}

/// "a4:c3:f0:11:22:33".
fn colon_addr(a: u64) -> String {
    (0..6).rev().map(|i| format!("{:02x}", (a >> (i * 8)) & 0xFF)).collect::<Vec<_>>().join(":")
}

/// Remote addresses of paired devices: `BTHENUM\DEV_<addr>\...` (Classic) and
/// `BTHLE\DEV_<addr>\...` (LE) device nodes.
fn paired_addrs() -> Vec<(u64, bool)> {
    let mut out = Vec::new();
    for (e, classic) in [("BTHENUM", true), ("BTHLE", false)] {
        for id in ids(Some(e)) {
            let t = from_wide(&id).to_uppercase();
            let Some(rest) = t.split('\\').nth(1).and_then(|p| p.strip_prefix("DEV_")) else { continue };
            if let Ok(a) = u64::from_str_radix(rest, 16) {
                if rest.len() == 12 && a != 0 && !out.contains(&(a, classic)) {
                    out.push((a, classic));
                }
            }
        }
    }
    out
}

/// Endpoint id of each paired device: (id, remote address, Classic).
fn aep_ids() -> Vec<(String, u64, bool)> {
    let Some(local) = local_radio() else { return Vec::new() };
    paired_addrs()
        .into_iter()
        .map(|(remote, classic)| {
            let id = if classic {
                format!("Bluetooth#Bluetooth{}-{}", colon_addr(local), colon_addr(remote))
            } else {
                format!("BluetoothLE#BluetoothLE{}-{}", colon_addr(local), colon_addr(remote))
            };
            (id, remote, classic)
        })
        .collect()
}

/// The paired endpoints fetched one by one (empty when the radio or the nodes can't be read).
fn direct_aeps() -> Vec<Aep> {
    use windows_sys::Win32::Devices::DeviceQuery::{DevFreeObjectProperties, DevGetObjectProperties};
    let req: Vec<DEVPROPCOMPKEY> = REQUESTED.iter().map(|k| compkey(*k)).collect();
    let mut out = Vec::new();
    for (id, remote, classic) in aep_ids() {
        let w = wide(&id);
        let mut n: u32 = 0;
        let mut props: *mut DEVPROPERTY = null_mut();
        // SAFETY: NUL-terminated id; `req` outlives the call; valid out pointers.
        let hr = unsafe { DevGetObjectProperties(DevObjectTypeAEP, w.as_ptr(), DevQueryFlagNone as u32, req.len() as u32, req.as_ptr(), &mut n, &mut props) };
        if hr < 0 || props.is_null() {
            continue;
        }
        // SAFETY: `props` holds `n` entries until DevFreeObjectProperties.
        let list = unsafe { std::slice::from_raw_parts(props, n as usize) };
        let mut a = parse_aep(list);
        // SAFETY: frees what DevGetObjectProperties returned; `list` is not used after.
        unsafe { DevFreeObjectProperties(n, props) };
        a.addr = Some(remote);
        if a.protocol == 0 {
            a.protocol = if classic { PROTO_CLASSIC } else { PROTO_LE };
        }
        if a.paired != Some(false) && a.container.is_some() {
            out.push(a);
        }
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    /// Bluetooth protocols and `IsPaired == true`.
    PairedBluetooth,
    /// Bluetooth protocols only.
    Bluetooth,
    /// Last resort: every endpoint (slow; only ever runs on the Bluetooth reader thread).
    None,
}

/// `DevGetObjects` over the association endpoints. `None` when the call failed.
fn query_aeps(filter: Filter) -> Option<Vec<Aep>> {
    let req: Vec<DEVPROPCOMPKEY> = REQUESTED
        .iter()
        .map(|k| DEVPROPCOMPKEY { Key: *k, Store: DEVPROP_STORE_SYSTEM, LocaleName: null() })
        .collect();
    let mut yes: u8 = DEVPROP_TRUE;
    let mut classic = GUID::from_u128(PROTO_CLASSIC);
    let mut le = GUID::from_u128(PROTO_LE);
    let prop = |op, key: DEVPROPKEY, ty, size: usize, buf: *mut c_void| DEVPROP_FILTER_EXPRESSION {
        Operator: op,
        Property: DEVPROPERTY {
            CompKey: DEVPROPCOMPKEY { Key: key, Store: DEVPROP_STORE_SYSTEM, LocaleName: null() },
            Type: ty,
            BufferSize: size as u32,
            Buffer: buf,
        },
    };
    let marker = |op| prop(op, K_PROTOCOL, 0, 0, null_mut());
    let gsize = std::mem::size_of::<GUID>();
    // Top-level terms are ANDed: (protocol == Classic OR protocol == LE) AND paired.
    let mut filters: Vec<DEVPROP_FILTER_EXPRESSION> = Vec::new();
    if filter != Filter::None {
        filters.push(marker(DEVPROP_OPERATOR_OR_OPEN));
        filters.push(prop(DEVPROP_OPERATOR_EQUALS, K_PROTOCOL, DEVPROP_TYPE_GUID, gsize, &mut classic as *mut GUID as *mut c_void));
        filters.push(prop(DEVPROP_OPERATOR_EQUALS, K_PROTOCOL, DEVPROP_TYPE_GUID, gsize, &mut le as *mut GUID as *mut c_void));
        filters.push(marker(DEVPROP_OPERATOR_OR_CLOSE));
    }
    if filter == Filter::PairedBluetooth {
        filters.push(prop(DEVPROP_OPERATOR_EQUALS, K_PAIRED, DEVPROP_TYPE_BOOLEAN, 1, &mut yes as *mut u8 as *mut c_void));
    }
    let filtered = filter == Filter::PairedBluetooth;
    let (nfilter, pfilter) = if filters.is_empty() { (0, null()) } else { (filters.len() as u32, filters.as_ptr()) };
    let mut count: u32 = 0;
    let mut objs: *mut DEV_OBJECT = null_mut();
    // SAFETY: `req`, `filters` and the values they point at (`yes`, `classic`, `le`) outlive the call; the out pointers are valid locals.
    let hr = unsafe {
        DevGetObjects(
            DevObjectTypeAEP,
            DevQueryFlagNone as u32,
            req.len() as u32,
            req.as_ptr(),
            nfilter,
            pfilter,
            &mut count,
            &mut objs,
        )
    };
    if hr < 0 {
        return None;
    }
    if objs.is_null() || count == 0 {
        return Some(Vec::new());
    }
    // SAFETY: on success `objs` points at `count` DEV_OBJECTs owned by Device Query until
    // DevFreeObjects below; we only read them in between.
    let list = unsafe { std::slice::from_raw_parts(objs as *const DEV_OBJECT, count as usize) };
    let mut out = Vec::new();
    for o in list {
        let props: &[DEVPROPERTY] = if o.pProperties.is_null() || o.cPropertyCount == 0 {
            &[]
        } else {
            // SAFETY: pProperties holds cPropertyCount entries, valid until DevFreeObjects.
            unsafe { std::slice::from_raw_parts(o.pProperties, o.cPropertyCount as usize) }
        };
        let mut a = parse_aep(props);
        a.addr = addr_from_aep_id(&pcwstr(o.pszObjectId));
        let bluetooth = a.protocol == PROTO_CLASSIC || a.protocol == PROTO_LE;
        let paired = match a.paired {
            Some(p) => p,
            None => filtered,
        };
        if bluetooth && paired {
            out.push(a);
        }
    }
    // SAFETY: frees exactly what DevGetObjects returned; `list` and `props` are not used after.
    unsafe { DevFreeObjects(count, objs) };
    Some(out)
}

fn parse_aep(props: &[DEVPROPERTY]) -> Aep {
    let mut a = Aep::default();
    for p in props {
        let Some(b) = value_bytes(p) else { continue };
        let k = &p.CompKey.Key;
        let t = p.Type;
        if same_key(k, &K_NAME) {
            if t == DEVPROP_TYPE_STRING {
                a.name = utf16_string(b);
            }
        } else if same_key(k, &K_PAIRED) {
            a.paired = as_bool(t, b);
        } else if same_key(k, &K_CONNECTED) {
            a.connected = as_bool(t, b).unwrap_or(false);
        } else if same_key(k, &K_PROTOCOL) {
            a.protocol = as_guid(t, b).unwrap_or(0);
        } else if same_key(k, &K_CONTAINER) {
            a.container = as_guid(t, b);
        } else if same_key(k, &K_COD_MAJOR) {
            a.major = as_uint(t, b);
        } else if same_key(k, &K_COD_MINOR) {
            a.minor = as_uint(t, b);
        } else if same_key(k, &K_APPEARANCE) {
            a.appearance = as_uint(t, b).and_then(|v| u16::try_from(v).ok());
        } else if same_key(k, &K_LAST_SEEN) && t == DEVPROP_TYPE_FILETIME && b.len() >= 8 {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&b[..8]);
            a.last_seen = filetime_to_unix(u64::from_le_bytes(raw));
        }
    }
    a
}

/// The value bytes of a property; `None` when absent or empty (Device Query returns requested
/// but missing properties with an empty type and no buffer).
fn value_bytes(p: &DEVPROPERTY) -> Option<&[u8]> {
    if p.Buffer.is_null() || p.BufferSize == 0 {
        return None;
    }
    // SAFETY: Device Query owns BufferSize bytes at Buffer until DevFreeObjects.
    Some(unsafe { std::slice::from_raw_parts(p.Buffer as *const u8, p.BufferSize as usize) })
}

fn same_key(a: &DEVPROPKEY, b: &DEVPROPKEY) -> bool {
    a.pid == b.pid && guid_u128(&a.fmtid) == guid_u128(&b.fmtid)
}

fn guid_u128(g: &GUID) -> u128 {
    (g.data1 as u128) << 96
        | (g.data2 as u128) << 80
        | (g.data3 as u128) << 64
        | u64::from_be_bytes(g.data4) as u128
}

/// A GUID in its in-memory (little-endian `data1..3`) layout.
fn as_guid(t: u32, b: &[u8]) -> Option<u128> {
    if t != DEVPROP_TYPE_GUID || b.len() < 16 {
        return None;
    }
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u128;
    let d2 = u16::from_le_bytes([b[4], b[5]]) as u128;
    let d3 = u16::from_le_bytes([b[6], b[7]]) as u128;
    let mut d4 = [0u8; 8];
    d4.copy_from_slice(&b[8..16]);
    Some(d1 << 96 | d2 << 80 | d3 << 64 | u64::from_be_bytes(d4) as u128)
}

/// "{xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx}", lowercase.
fn guid_string(g: u128) -> String {
    format!(
        "{{{:08x}-{:04x}-{:04x}-{:04x}-{:012x}}}",
        (g >> 96) as u32,
        (g >> 80) as u16,
        (g >> 64) as u16,
        (g >> 48) as u16,
        (g & 0xFFFF_FFFF_FFFF) as u64
    )
}

fn as_bool(t: u32, b: &[u8]) -> Option<bool> {
    (t == DEVPROP_TYPE_BOOLEAN).then(|| b[0] != 0)
}

/// Any small integer type (Windows stores CoD parts and appearance with varying widths).
fn as_uint(t: u32, b: &[u8]) -> Option<u32> {
    match t {
        DEVPROP_TYPE_BYTE => b.first().map(|&v| v as u32),
        DEVPROP_TYPE_UINT16 | DEVPROP_TYPE_INT16 if b.len() >= 2 => {
            Some(u16::from_le_bytes([b[0], b[1]]) as u32)
        }
        DEVPROP_TYPE_UINT32 | DEVPROP_TYPE_INT32 if b.len() >= 4 => {
            Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        }
        _ => None,
    }
}

/// NUL-terminated UTF-16 bytes to a trimmed string.
fn utf16_string(b: &[u8]) -> String {
    let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    from_wide(&w).trim().to_string()
}

/// FILETIME (100 ns ticks since 1601) to unix seconds; `None` for 0 / before 1970.
fn filetime_to_unix(ft: u64) -> Option<u64> {
    if ft == 0 {
        return None;
    }
    (ft / TICKS_PER_SEC).checked_sub(UNIX_EPOCH_SECS)
}

// ---------------------------------------------------------------------------------------------
// Merge
// ---------------------------------------------------------------------------------------------

/// A device being built from its endpoints.
struct Acc {
    dev: BtDevice,
    major: Option<u32>,
    minor: Option<u32>,
    appearance: Option<u16>,
    /// `dev.name` came from the Classic endpoint.
    classic_name: bool,
    /// Bluetooth addresses of its endpoints.
    addrs: Vec<u64>,
}

/// One `BtDevice` per container; adds batteries and the kind.
fn merge(aeps: Vec<Aep>, bat: &Batteries, services: &HashMap<u64, Classic>) -> Vec<BtDevice> {
    let mut map: HashMap<u128, Acc> = HashMap::new();
    for a in aeps {
        let Some(cid) = a.container else { continue };
        let acc = map.entry(cid).or_insert_with(|| Acc {
            dev: BtDevice { id: guid_string(cid), ..Default::default() },
            major: None,
            minor: None,
            appearance: None,
            classic_name: false,
            addrs: Vec::new(),
        });
        let classic = a.protocol == PROTO_CLASSIC;
        if let Some(x) = a.addr {
            acc.addrs.push(x);
            if classic {
                acc.dev.addr = Some(x);
            }
        }
        acc.dev.classic |= classic;
        acc.dev.le |= !classic;
        acc.dev.connected |= a.connected;
        acc.dev.last_seen = acc.dev.last_seen.max(a.last_seen);
        acc.major = acc.major.or(a.major);
        acc.minor = acc.minor.or(a.minor);
        acc.appearance = acc.appearance.or(a.appearance);
        if !a.name.is_empty() && (acc.dev.name.is_empty() || (classic && !acc.classic_name)) {
            acc.dev.name = a.name;
            acc.classic_name = classic;
        }
    }
    let mut out = Vec::with_capacity(map.len());
    for (cid, mut acc) in map {
        acc.dev.battery = bat.find(cid, &acc.addrs);
        if acc.dev.name.is_empty() && acc.dev.battery.is_none() {
            continue;
        }
        acc.dev.kind = kind_from(acc.major, acc.minor, acc.appearance, &acc.dev.name);
        let audio = matches!(acc.dev.kind, Kind::Earbuds | Kind::Headphones | Kind::Headset);
        acc.dev.sony = acc
            .addrs
            .iter()
            .filter_map(|x| services.get(x))
            .find_map(|c| [super::sony::SVC_V2, super::sony::SVC_V1].into_iter().find(|s| c.services.contains(s)));
        acc.dev.hands_free_off = audio
            && acc.dev.battery.is_none()
            && acc.addrs.iter().filter_map(|x| services.get(x)).any(|c| !c.services.is_empty() && !c.has(SVC_HANDS_FREE));
        out.push(acc.dev);
    }
    out
}

/// Fills levels from Sony's own channel: left, right and case, or one battery.
fn apply_sony(list: &mut [BtDevice], levels: &HashMap<u64, super::sony::Level>) {
    for d in list.iter_mut() {
        let Some(l) = d.addr.and_then(|a| levels.get(&a)) else { continue };
        if l.left.is_some() || l.right.is_some() {
            d.left = l.left;
            d.right = l.right;
        } else if l.single.is_some() {
            // Sony's own reading is newer than the level Windows keeps.
            d.battery = l.single;
        }
        if l.case.is_some() {
            d.case = l.case;
        }
        if d.charging.is_none() {
            d.charging = l.charging;
        }
        d.parts = l.parts;
    }
}

/// Adds what Logitech devices report over HID++: the level (and charging) for a paired
/// Bluetooth device Windows has none for, matched by container id, else by name; a device
/// on a USB receiver becomes its own entry (or fills the paired entry of the same name).
fn merge_logi(list: &mut Vec<BtDevice>, logi: Vec<super::logi::LogiDev>) {
    for l in logi {
        let same_name = |d: &BtDevice| {
            let (a, b) = (d.name.to_lowercase(), l.name.to_lowercase());
            !a.is_empty() && !b.is_empty() && (a == b || a.starts_with(&b) || b.starts_with(&a))
        };
        let by_cid = l.container.map(guid_string).and_then(|c| list.iter().position(|d| d.id == c));
        let hit = by_cid.or_else(|| list.iter().position(|d| same_name(d) && !d.receiver));
        match hit {
            Some(i) => {
                let d = &mut list[i];
                if l.battery.is_some() {
                    d.battery = l.battery;
                }
                d.charging = l.charging.or(d.charging);
                if l.receiver && !d.connected {
                    d.connected = true;
                    d.receiver = true;
                }
            }
            None => list.push(BtDevice {
                id: format!("{{logi-{:016x}}}", fnv(&l.key)),
                name: l.name,
                kind: l.kind,
                connected: true,
                battery: l.battery,
                charging: l.charging,
                receiver: l.receiver,
                ..Default::default()
            }),
        }
    }
}

/// Sets `mic_off` on audio devices (one endpoint enumeration, a few ms).
fn mark_mic_off(list: &mut [BtDevice]) {
    let audio = |d: &BtDevice| matches!(d.kind, Kind::Earbuds | Kind::Headphones | Kind::Headset);
    if !list.iter().any(|d| audio(d) && d.classic) {
        return;
    }
    let eps = super::btaudio::endpoints();
    for d in list.iter_mut().filter(|d| audio(d) && d.classic && !d.hands_free_off) {
        if let Some(c) = super::btaudio::parse_guid(&d.id) {
            d.mic_off = super::btaudio::mic_off(&eps, c);
            d.hands_free_idle = d.connected && d.battery.is_none() && super::btaudio::hands_free_idle(&eps, c);
        }
    }
}

/// FNV-1a: a short stable id from a path.
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

fn sort(out: &mut [BtDevice]) {
    out.sort_by(|a, b| {
        a.nearby
            .cmp(&b.nearby)
            .then(b.connected.cmp(&a.connected))
            .then((a.kind as u8).cmp(&(b.kind as u8)))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.id.cmp(&b.id))
    });
}

// ---------------------------------------------------------------------------------------------
// Battery (configuration manager)
// ---------------------------------------------------------------------------------------------

/// One device node that carries the battery property.
struct BatNode {
    id: String,
    container: Option<u128>,
    pct: u8,
}

/// Battery percent by container id and by Bluetooth address. A device can have the value on
/// several nodes (copies); the highest wins.
#[derive(Default)]
struct Batteries {
    by_cid: HashMap<u128, u8>,
    by_addr: HashMap<u64, u8>,
}

impl Batteries {
    fn from_nodes(nodes: &[BatNode]) -> Self {
        let mut b = Batteries::default();
        for n in nodes {
            if let Some(c) = n.container {
                let e = b.by_cid.entry(c).or_insert(n.pct);
                *e = (*e).max(n.pct);
            }
            if let Some(x) = addr_from_instance(&n.id) {
                let e = b.by_addr.entry(x).or_insert(n.pct);
                *e = (*e).max(n.pct);
            }
        }
        b
    }

    fn find(&self, cid: u128, addrs: &[u64]) -> Option<u8> {
        self.by_cid.get(&cid).copied().or_else(|| addrs.iter().filter_map(|x| self.by_addr.get(x).copied()).max())
    }
}

/// Bluetooth enumerators scanned when Device Query can't filter on the battery property.
const BT_ENUMS: [&str; 4] = ["BTHENUM", "BTHLE", "BTHLEDEVICE", "BTHHFENUM"];

/// Every present device node with a battery level: one Device Query filtered on the property
/// existing, or a scan of the Bluetooth enumerators when that query fails.
fn battery_nodes() -> Vec<BatNode> {
    query_battery_nodes().unwrap_or_else(scan_battery_nodes)
}

fn query_battery_nodes() -> Option<Vec<BatNode>> {
    let filter = DEVPROP_FILTER_EXPRESSION {
        Operator: DEVPROP_OPERATOR_EXISTS,
        Property: DEVPROPERTY {
            CompKey: compkey(K_BATTERY),
            Type: DEVPROP_TYPE_EMPTY,
            BufferSize: 0,
            Buffer: null_mut(),
        },
    };
    let req = [compkey(K_BATTERY), compkey(DEVPKEY_Device_ContainerId)];
    let objs = Objects::get(DevObjectTypeDevice, DevQueryFlagNone as u32, &req, std::slice::from_ref(&filter))?;
    let mut out = Vec::new();
    for (id, props) in objs.iter() {
        let mut pct = None;
        let mut container = None;
        for p in props {
            let Some(b) = value_bytes(p) else { continue };
            if same_key(&p.CompKey.Key, &K_BATTERY) {
                pct = as_uint(p.Type, b).filter(|&v| v <= MAX_PCT as u32).map(|v| v as u8);
            } else if same_key(&p.CompKey.Key, &DEVPKEY_Device_ContainerId) {
                container = as_guid(p.Type, b);
            }
        }
        if let Some(pct) = pct {
            out.push(BatNode { id, container, pct });
        }
    }
    Some(out)
}

fn scan_battery_nodes() -> Vec<BatNode> {
    let mut out = Vec::new();
    for e in BT_ENUMS {
        for id in ids(Some(e)) {
            let Some(node) = locate(&id) else { continue };
            let Some(pct) = node_battery(node) else { continue };
            out.push(BatNode { id: from_wide(&id), container: node_container(node), pct });
        }
    }
    out
}

/// Present device instance ids (NUL-terminated each), under one enumerator or all of them.
fn ids(enumerator: Option<&str>) -> Vec<Vec<u16>> {
    let list = id_list(enumerator);
    let mut out = Vec::new();
    let mut start = 0;
    while start < list.len() && list[start] != 0 {
        let Some(len) = list[start..].iter().position(|&c| c == 0) else { break };
        let end = start + len;
        out.push(list[start..=end].to_vec());
        start = end + 1;
    }
    out
}

/// Multi-string of present device ids under one enumerator (empty on failure).
fn id_list(enumerator: Option<&str>) -> Vec<u16> {
    let f = enumerator.map(wide);
    let fp = f.as_ref().map_or(null(), |f| f.as_ptr());
    let flags = if f.is_some() { CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT } else { CM_GETIDLIST_FILTER_PRESENT };
    for _ in 0..2 {
        let mut len: u32 = 0;
        // SAFETY: `fp` is null or NUL-terminated; `len` is a valid out pointer.
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut len, fp, flags) } != CR_SUCCESS
            || len == 0
            || len > MAX_ID_LIST
        {
            return Vec::new();
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units.
        let cr = unsafe { CM_Get_Device_ID_ListW(fp, buf.as_mut_ptr(), len, flags) };
        if cr == CR_SUCCESS {
            return buf;
        }
        if cr != CR_BUFFER_SMALL {
            break;
        }
    }
    Vec::new()
}

/// DevNode handle for a NUL-terminated device instance id.
fn locate(id: &[u16]) -> Option<u32> {
    let mut inst: u32 = 0;
    // SAFETY: `id` is NUL-terminated (it ends at the list's terminator).
    let cr = unsafe { CM_Locate_DevNodeW(&mut inst, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) };
    (cr == CR_SUCCESS).then_some(inst)
}

/// A node property into a small stack buffer: its type and the valid bytes.
fn node_prop(node: u32, k: &DEVPROPKEY) -> Option<(u32, [u8; 16], usize)> {
    let mut ty: u32 = 0;
    let mut buf = [0u8; 16];
    let mut size = buf.len() as u32;
    // SAFETY: `buf`/`size` describe a valid 16-byte buffer; `k` points at a valid key.
    let cr = unsafe { CM_Get_DevNode_PropertyW(node, k, &mut ty, buf.as_mut_ptr(), &mut size, 0) };
    (cr == CR_SUCCESS && size as usize <= buf.len()).then_some((ty, buf, size as usize))
}

fn node_battery(node: u32) -> Option<u8> {
    let (ty, buf, size) = node_prop(node, &K_BATTERY)?;
    as_uint(ty, &buf[..size]).filter(|&v| v <= MAX_PCT as u32).map(|v| v as u8)
}

/// Container id of a device node, from its NUL-terminated instance id.
pub(super) fn container_of_instance(id: &[u16]) -> Option<u128> {
    node_container(locate(id)?)
}

fn node_container(node: u32) -> Option<u128> {
    let (ty, buf, size) = node_prop(node, &DEVPKEY_Device_ContainerId)?;
    as_guid(ty, &buf[..size])
}

// ---------------------------------------------------------------------------------------------
// Classic services (Bluetooth API)
// ---------------------------------------------------------------------------------------------

/// A remembered Classic device and the services Windows has enabled for it.
struct Classic {
    name: String,
    connected: bool,
    cod: u32,
    services: Vec<u128>,
}

impl Classic {
    fn has(&self, uuid16: u16) -> bool {
        self.services.contains(&uuid(uuid16))
    }
}

/// Hands-Free (the service Classic battery levels arrive over) and a few others, for the report.
pub(super) const SVC_HANDS_FREE: u16 = 0x111E;
const SVC_NAMES: [(u16, &str); 9] = [
    (0x111E, "Hands-Free (battery + mic)"),
    (0x1108, "Headset (old mic profile)"),
    (0x110B, "Audio sink (A2DP)"),
    (0x110E, "Remote control (AVRCP)"),
    (0x110C, "Remote control target (AVRCP)"),
    (0x1124, "HID"),
    (0x1101, "Serial port"),
    (0x112F, "Phonebook"),
    (0x1132, "Messages"),
];

/// A Bluetooth SIG 16-bit UUID as a full 128-bit service id.
pub(super) const fn uuid(short: u16) -> u128 {
    (short as u128) << 96 | 0x0000_1000_8000_0080_5F9B_34FB
}

/// Remembered Classic devices by address, with their enabled services. No inquiry (no radio
/// scan), so it only reads Windows' own records: a few ms.
fn classic_services() -> HashMap<u64, Classic> {
    use windows_sys::Win32::Devices::Bluetooth::{
        BluetoothEnumerateInstalledServices, BluetoothFindDeviceClose, BluetoothFindFirstDevice,
        BluetoothFindNextDevice, BLUETOOTH_DEVICE_INFO, BLUETOOTH_DEVICE_SEARCH_PARAMS,
    };
    let mut out = HashMap::new();
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: 1,
        fReturnRemembered: 1,
        fReturnUnknown: 0,
        fReturnConnected: 1,
        fIssueInquiry: 0,
        cTimeoutMultiplier: 0,
        hRadio: null_mut(),
    };
    // SAFETY: plain C struct; all-zero is a valid value before dwSize is set.
    let mut info: BLUETOOTH_DEVICE_INFO = unsafe { std::mem::zeroed() };
    info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
    // SAFETY: `params` and `info` are valid, sized structs.
    let find = unsafe { BluetoothFindFirstDevice(&params, &mut info) };
    if find.is_null() {
        return out;
    }
    loop {
        let mut guids = [GUID::from_u128(0); 32];
        let mut n = guids.len() as u32;
        // SAFETY: `guids` holds `n` entries; `info` came from the find call.
        let err = unsafe { BluetoothEnumerateInstalledServices(null_mut(), &info, &mut n, guids.as_mut_ptr()) };
        let services = if err == 0 { guids[..(n as usize).min(guids.len())].iter().map(guid_u128).collect() } else { Vec::new() };
        // SAFETY: the union is always a valid u64.
        let addr = unsafe { info.Address.Anonymous.ullLong } & 0xFFFF_FFFF_FFFF;
        out.insert(addr, Classic { name: from_wide(&info.szName), connected: info.fConnected != 0, cod: info.ulClassofDevice, services });
        info.dwSize = std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32;
        // SAFETY: `find` is open; `info` is sized.
        if unsafe { BluetoothFindNextDevice(find, &mut info) } == 0 {
            break;
        }
    }
    // SAFETY: closes the handle opened above, once.
    unsafe { BluetoothFindDeviceClose(find) };
    out
}

// ---------------------------------------------------------------------------------------------
// Shared helpers
// ---------------------------------------------------------------------------------------------

fn compkey(k: DEVPROPKEY) -> DEVPROPCOMPKEY {
    DEVPROPCOMPKEY { Key: k, Store: DEVPROP_STORE_SYSTEM, LocaleName: null() }
}

/// The objects of one `DevGetObjects` call, freed on drop.
struct Objects {
    count: u32,
    ptr: *mut DEV_OBJECT,
}

impl Objects {
    /// `None` when the call failed.
    fn get(ty: DEV_OBJECT_TYPE, flags: u32, req: &[DEVPROPCOMPKEY], filter: &[DEVPROP_FILTER_EXPRESSION]) -> Option<Self> {
        Self::get_hr(ty, flags, req, filter).ok()
    }

    /// The HRESULT on failure (for the debug report).
    fn get_hr(ty: DEV_OBJECT_TYPE, flags: u32, req: &[DEVPROPCOMPKEY], filter: &[DEVPROP_FILTER_EXPRESSION]) -> Result<Self, i32> {
        let mut count: u32 = 0;
        let mut ptr: *mut DEV_OBJECT = null_mut();
        let (nf, pf) = if filter.is_empty() { (0, null()) } else { (filter.len() as u32, filter.as_ptr()) };
        let preq = if req.is_empty() { null() } else { req.as_ptr() };
        // SAFETY: `req` and `filter` outlive the call; the out pointers are valid locals.
        let hr = unsafe { DevGetObjects(ty, flags, req.len() as u32, preq, nf, pf, &mut count, &mut ptr) };
        if hr < 0 {
            return Err(hr);
        }
        Ok(Objects { count: if ptr.is_null() { 0 } else { count }, ptr })
    }

    /// (object id, properties) per object.
    fn iter(&self) -> impl Iterator<Item = (String, &[DEVPROPERTY])> {
        let list: &[DEV_OBJECT] = if self.ptr.is_null() || self.count == 0 {
            &[]
        } else {
            // SAFETY: `ptr` holds `count` objects until drop.
            unsafe { std::slice::from_raw_parts(self.ptr, self.count as usize) }
        };
        list.iter().map(|o| {
            let props: &[DEVPROPERTY] = if o.pProperties.is_null() || o.cPropertyCount == 0 {
                &[]
            } else {
                // SAFETY: pProperties holds cPropertyCount entries until drop.
                unsafe { std::slice::from_raw_parts(o.pProperties, o.cPropertyCount as usize) }
            };
            (pcwstr(o.pszObjectId), props)
        })
    }
}

impl Drop for Objects {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            // SAFETY: frees exactly what DevGetObjects returned, once.
            unsafe { DevFreeObjects(self.count, self.ptr) };
        }
    }
}

/// A NUL-terminated wide string from the system (capped; empty for null).
fn pcwstr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0usize;
    // SAFETY: the system string is NUL-terminated; the cap guards against a bad pointer run.
    while n < 4096 && unsafe { *p.add(n) } != 0 {
        n += 1;
    }
    // SAFETY: `n` units were just read.
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, n) })
}

/// Remote address from an endpoint id such as
/// `Bluetooth#Bluetooth00:1a:7d:da:71:13-a4:c3:f0:11:22:33` (the part after the last `-`).
fn addr_from_aep_id(id: &str) -> Option<u64> {
    let tail = id.rsplit('-').next()?;
    if tail.len() != 17 {
        return None;
    }
    let hex: String = tail.split(':').collect();
    (hex.len() == 12).then(|| u64::from_str_radix(&hex, 16).ok()).flatten().filter(|&v| v != 0)
}

/// Bluetooth address inside a device instance id: the first 12-hex-digit token outside braces,
/// e.g. `BTHLE\DEV_A4C3F0112233\...` or `BTHENUM\{...}_VID&...\7&2d8a&0&A4C3F0112233_C00000000`.
fn addr_from_instance(id: &str) -> Option<u64> {
    let mut plain = String::with_capacity(id.len());
    let mut depth = 0;
    for c in id.chars() {
        match c {
            '{' => depth += 1,
            '}' => depth = (depth - 1).max(0),
            _ if depth == 0 => plain.push(c),
            _ => plain.push(' '),
        }
    }
    plain
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|t| t.len() == 12 && t.chars().all(|c| c.is_ascii_hexdigit()))
        .filter_map(|t| u64::from_str_radix(t, 16).ok())
        .find(|&v| v != 0)
}

// ---------------------------------------------------------------------------------------------
// Debug report
// ---------------------------------------------------------------------------------------------

/// Writes [`debug_report`] to `%LOCALAPPDATA%\ResourceMonitor\bluetooth-debug.txt`.
/// `--bt-watch`: runs the page's own reader (cache, Logitech hold, Sony channel, AirPods
/// module) for 40 s and writes what the page would show every 5 s to bluetooth-watch.txt.
pub fn write_watch() -> Option<std::path::PathBuf> {
    use std::fmt::Write;
    let mut r = BtReader::default();
    let mut o = String::new();
    let t = std::time::Instant::now();
    let first = r.latest();
    let _ = writeln!(o, "at start (saved list): {} device(s)", first.len());
    for d in first.iter() {
        let _ = writeln!(o, "    {}", watch_line(d));
    }
    while t.elapsed() < std::time::Duration::from_secs(40) {
        r.request();
        std::thread::sleep(std::time::Duration::from_secs(5));
        let list = r.latest();
        let _ = writeln!(o, "after {} s:", t.elapsed().as_secs());
        for d in list.iter() {
            let _ = writeln!(o, "    {}", watch_line(d));
        }
    }
    let path = crate::util::data_dir().join("bluetooth-watch.txt");
    std::fs::write(&path, o.replace('\n', "\r\n")).ok()?;
    Some(path)
}

fn watch_line(d: &BtDevice) -> String {
    format!(
        "{} | connected {} | battery {:?} | left {:?} | right {:?} | case {:?} | charging {:?} | left/case/right charging {:?} | receiver {} | nearby {} | levels_at {:?} | case_at {:?}",
        d.name, d.connected, d.battery, d.left, d.right, d.case, d.charging, d.parts, d.receiver, d.nearby, d.levels_at, d.case_at
    )
}

pub fn write_debug_report() -> Option<std::path::PathBuf> {
    let path = crate::util::data_dir().join("bluetooth-debug.txt");
    std::fs::write(&path, debug_report().replace('\n', "\r\n")).ok()?;
    Some(path)
}

/// Everything the reader sees, as plain text: the final list, each battery source, and every
/// property of the paired endpoints and their device nodes, and the Classic services. Slow (100s of
/// ms): run it off the UI thread.
pub fn debug_report() -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let _ = writeln!(o, "Resource Monitor {} - Bluetooth debug report (unix time {now})", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(o, "Contains device names and Bluetooth addresses. Battery key: {{104ea319-6ee2-4701-bd47-8ddbf425bbe5}} 2");

    let _ = writeln!(o, "\n== 0. How long each source takes ==");
    let time = |f: &dyn Fn() -> String| {
        let t = std::time::Instant::now();
        let r = f();
        format!("{} ms, {r}", t.elapsed().as_millis())
    };
    let _ = writeln!(o, "local radio: {}", time(&|| format!("{:?}", local_radio().map(colon_addr))));
    let _ = writeln!(o, "paired device nodes: {}", time(&|| format!("{} address(es)", paired_addrs().len())));
    let _ = writeln!(o, "endpoints one by one: {}", time(&|| format!("{} found", direct_aeps().len())));
    let _ = writeln!(o, "endpoint query, paired + protocol: {}", time(&|| format!("{:?} found", query_aeps(Filter::PairedBluetooth).map(|v| v.len()))));
    // "Protocol only" is left out: on some PCs it waits 30 s for network discovery.
    let _ = writeln!(o, "battery nodes: {}", time(&|| format!("{} found", battery_nodes().len())));
    let _ = writeln!(o, "classic services: {}", time(&|| format!("{} device(s)", classic_services().len())));
    let _ = writeln!(o, "audio endpoints: {}", time(&|| format!("{} endpoint(s)", super::btaudio::endpoints().len())));
    let _ = writeln!(o, "logitech hid++: {}", time(&|| format!("{} answered", super::logi::Logi::default().read().len())));

    let _ = writeln!(o, "\n== 1. What the Bluetooth page shows ==");
    let shown = read();
    for d in &shown {
        let _ = writeln!(
            o,
            "{} | kind {:?} | connected {} | battery {:?} | classic {} le {} | hands-free off {} | hands-free idle {} | mic off {} | receiver {} | sony {} | container {}",
            d.name, d.kind, d.connected, d.battery, d.classic, d.le, d.hands_free_off, d.hands_free_idle, d.mic_off, d.receiver, d.sony.is_some(), d.id
        );
    }

    // The page also gets Sony's own levels (the reader thread's workers): the same here.
    let wanted: Vec<(u64, u128)> = shown.iter().filter(|d| d.connected).filter_map(|d| Some((d.addr?, d.sony?))).collect();
    if !wanted.is_empty() {
        let mut sony = super::sony::Sony::default();
        sony.tick(&wanted);
        let t = std::time::Instant::now();
        while sony.levels().len() < wanted.len() && t.elapsed() < std::time::Duration::from_secs(8) {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let mut page = shown.clone();
        apply_sony(&mut page, &sony.levels());
        let _ = writeln!(o, "With Sony's channel (after {} ms):", t.elapsed().as_millis());
        for d in page.iter().filter(|d| d.sony.is_some()) {
            let _ = writeln!(o, "{} | battery {:?} | left {:?} | right {:?} | case {:?} | charging {:?} | left/case/right charging {:?}", d.name, d.battery, d.left, d.right, d.case, d.charging, d.parts);
        }
        // Workers close their channels before section 8 opens its own.
        drop(sony);
        std::thread::sleep(std::time::Duration::from_millis(1500));
    }

    let _ = writeln!(o, "\n== 2. Device nodes with a battery level ==");
    let filter = DEVPROP_FILTER_EXPRESSION {
        Operator: DEVPROP_OPERATOR_EXISTS,
        Property: DEVPROPERTY { CompKey: compkey(K_BATTERY), Type: DEVPROP_TYPE_EMPTY, BufferSize: 0, Buffer: null_mut() },
    };
    match Objects::get_hr(DevObjectTypeDevice, DevQueryFlagAllProperties as u32, &[], std::slice::from_ref(&filter)) {
        Err(hr) => {
            let _ = writeln!(o, "Device Query failed: hr 0x{:08x}", hr as u32);
        }
        Ok(objs) => {
            let mut n = 0;
            for (id, props) in objs.iter() {
                n += 1;
                let _ = writeln!(o, "{id}");
                for p in props {
                    let lab = key_label(&p.CompKey.Key);
                    if !lab.is_empty() {
                        let _ = writeln!(o, "    {lab} = {}", prop_text(p));
                    }
                }
            }
            let _ = writeln!(o, "Device Query: {n} node(s)");
        }
    }
    let scan = scan_battery_nodes();
    let _ = writeln!(o, "Enumerator scan ({}): {} node(s)", BT_ENUMS.join(", "), scan.len());
    for b in &scan {
        let _ = writeln!(o, "    {} | {}% | container {}", b.id, b.pct, b.container.map(guid_string).unwrap_or_default());
    }

    let _ = writeln!(o, "\n== 3. Bluetooth endpoints, all properties ==");
    let mut containers: Vec<u128> = Vec::new();
    let mut addrs: Vec<u64> = Vec::new();
    // One by one by id: an endpoint query can wait 30 s on network discovery.
    for (id, remote, _) in aep_ids() {
        use windows_sys::Win32::Devices::DeviceQuery::{DevFreeObjectProperties, DevGetObjectProperties};
        let w = wide(&id);
        let mut n: u32 = 0;
        let mut props: *mut DEVPROPERTY = null_mut();
        // SAFETY: NUL-terminated id; no keys asked (all properties); valid out pointers.
        let hr = unsafe { DevGetObjectProperties(DevObjectTypeAEP, w.as_ptr(), DevQueryFlagAllProperties as u32, 0, null(), &mut n, &mut props) };
        if hr < 0 || props.is_null() {
            let _ = writeln!(o, "{id}: not found (hr 0x{:08x})", hr as u32);
            continue;
        }
        // SAFETY: `props` holds `n` entries until DevFreeObjectProperties.
        let list = unsafe { std::slice::from_raw_parts(props, n as usize) };
        containers.extend(parse_aep(list).container);
        addrs.push(remote);
        dump_props(&mut o, &id, list);
        // SAFETY: frees what DevGetObjectProperties returned; `list` is not used after.
        unsafe { DevFreeObjectProperties(n, props) };
    }
    containers.sort_unstable();
    containers.dedup();

    let _ = writeln!(o, "\n== 4. Their device nodes, all properties ==");
    for id in ids(None) {
        let Some(node) = locate(&id) else { continue };
        let text = from_wide(&id);
        let mine = node_container(node).is_some_and(|c| containers.contains(&c))
            || addr_from_instance(&text).is_some_and(|x| addrs.contains(&x));
        if !mine {
            continue;
        }
        let _ = writeln!(o, "{text}");
        for (k, ty, buf) in node_all_props(node) {
            let lab = key_label(&k);
            let _ = writeln!(o, "    {} {}{} = {}", guid_string(guid_u128(&k.fmtid)), k.pid, if lab.is_empty() { String::new() } else { format!(" ({lab})") }, value_text(ty, &buf));
        }
    }

    let _ = writeln!(o, "\n== 5. Classic devices and their enabled services ==");
    let mut cl: Vec<(u64, Classic)> = classic_services().into_iter().collect();
    cl.sort_by_key(|x| x.0);
    for (addr, c) in &cl {
        let _ = writeln!(o, "{} | {:012x} | connected {} | class of device 0x{:06x}", c.name, addr, c.connected, c.cod);
        if c.services.is_empty() {
            let _ = writeln!(o, "    (no services listed)");
        }
        for g in &c.services {
            let named = SVC_NAMES.iter().find(|x| uuid(x.0) == *g).map_or("", |x| x.1);
            let _ = writeln!(o, "    {} {named}", guid_string(*g));
        }
        if !c.has(SVC_HANDS_FREE) {
            let _ = writeln!(o, "    -> Hands-Free is OFF: Windows gets no battery level from this device over Classic.");
        }
    }

    let _ = writeln!(o, "\n== 6. Audio endpoints of these devices ==");
    super::btaudio::report(&mut o, &containers);

    let _ = writeln!(o, "\n== 7. Logitech HID collections (HID++ battery) ==");
    super::logi::report(&mut o);
    // A sleeping mouse answers nothing: keep asking for up to 20 s (move it meanwhile).
    let mut lg = super::logi::Logi::default();
    let t = std::time::Instant::now();
    let mut answers = lg.read();
    while answers.is_empty() && t.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(500));
        answers = super::logi::Logi::default().read();
    }
    let _ = writeln!(o, "HID++: {} answer(s) after {} ms", answers.len(), t.elapsed().as_millis());
    for d in answers {
        let _ = writeln!(o, "HID++ answer: {} | {:?} | battery {:?} | charging {:?} | receiver {} | container {} | {}", d.name, d.kind, d.battery, d.charging, d.receiver, d.container.map(guid_string).unwrap_or_default(), d.raw);
    }
    let _ = writeln!(o, "\n== 8. Sony channel (left / right / case) ==");
    let sonys: Vec<&BtDevice> = shown.iter().filter(|d| d.sony.is_some()).collect();
    if sonys.is_empty() {
        let _ = writeln!(o, "No paired device lists Sony's service.");
    }
    for d in sonys {
        let (Some(addr), Some(svc)) = (d.addr, d.sony) else { continue };
        if !d.connected {
            let _ = writeln!(o, "{} | not connected, not asked", d.name);
            continue;
        }
        let _ = writeln!(o, "{} | {addr:012x} | service {}", d.name, guid_string(svc));
        o.push_str(&super::sony::probe(addr, svc));
    }
    let _ = writeln!(o, "\n== 9. Nearby BLE advertisements (helper module, 20 s) ==");
    o.push_str(&super::btmod::scan_report(20));
    o
}

fn dump_props(o: &mut String, id: &str, props: &[DEVPROPERTY]) {
    use std::fmt::Write;
    let _ = writeln!(o, "{id}");
    for p in props {
        if p.Type == DEVPROP_TYPE_EMPTY {
            continue;
        }
        let k = &p.CompKey.Key;
        let lab = key_label(k);
        let _ = writeln!(o, "    {} {}{} = {}", guid_string(guid_u128(&k.fmtid)), k.pid, if lab.is_empty() { String::new() } else { format!(" ({lab})") }, prop_text(p));
    }
}

fn prop_text(p: &DEVPROPERTY) -> String {
    value_text(p.Type, value_bytes(p).unwrap_or(&[]))
}

/// Every property of a device node: key, type and bytes.
fn node_all_props(node: u32) -> Vec<(DEVPROPKEY, u32, Vec<u8>)> {
    let mut n: u32 = 0;
    // SAFETY: a null array with count 0 asks for the needed count.
    unsafe { CM_Get_DevNode_Property_Keys(node, null_mut(), &mut n, 0) };
    if n == 0 || n > 4096 {
        return Vec::new();
    }
    let mut keys = vec![DEVPROPKEY { fmtid: GUID::from_u128(0), pid: 0 }; n as usize];
    // SAFETY: `keys` holds `n` entries.
    if unsafe { CM_Get_DevNode_Property_Keys(node, keys.as_mut_ptr(), &mut n, 0) } != CR_SUCCESS {
        return Vec::new();
    }
    keys.truncate(n as usize);
    let mut out = Vec::with_capacity(keys.len());
    for k in keys {
        let mut ty: u32 = 0;
        let mut size: u32 = 0;
        // SAFETY: null buffer with size 0 asks for the needed size.
        unsafe { CM_Get_DevNode_PropertyW(node, &k, &mut ty, null_mut(), &mut size, 0) };
        let mut buf = vec![0u8; size.min(1 << 16) as usize];
        let mut size2 = buf.len() as u32;
        // SAFETY: `buf` holds `size2` bytes.
        let cr = unsafe { CM_Get_DevNode_PropertyW(node, &k, &mut ty, buf.as_mut_ptr(), &mut size2, 0) };
        if cr == CR_SUCCESS {
            buf.truncate(size2 as usize);
            out.push((k, ty, buf));
        } else {
            out.push((k, u32::MAX, Vec::new()));
        }
    }
    out
}

/// Names for the keys that matter when reading a report.
fn key_label(k: &DEVPROPKEY) -> &'static str {
    const FRIENDLY: DEVPROPKEY = key(0xA45C254E_DF1C_4EFD_8020_67D146A850E0, 14);
    const DESC: DEVPROPKEY = key(0xA45C254E_DF1C_4EFD_8020_67D146A850E0, 2);
    if same_key(k, &K_BATTERY) {
        "BATTERY"
    } else if same_key(k, &DEVPKEY_Device_ContainerId) || same_key(k, &K_CONTAINER) {
        "ContainerId"
    } else if same_key(k, &K_NAME) {
        "Name"
    } else if same_key(k, &FRIENDLY) {
        "FriendlyName"
    } else if same_key(k, &DESC) {
        "DeviceDesc"
    } else if same_key(k, &K_CONNECTED) {
        "IsConnected"
    } else if same_key(k, &K_PAIRED) {
        "IsPaired"
    } else if same_key(k, &K_PROTOCOL) {
        "ProtocolId"
    } else {
        ""
    }
}

/// A property value as short text.
fn value_text(ty: u32, b: &[u8]) -> String {
    const MAX: usize = 160;
    if ty == u32::MAX {
        return "(read failed)".into();
    }
    let s = match ty {
        DEVPROP_TYPE_STRING => utf16_string(b),
        t if t == DEVPROP_TYPE_STRING | DEVPROP_TYPEMOD_LIST => {
            let w: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            w.split(|&c| c == 0).filter(|p| !p.is_empty()).map(String::from_utf16_lossy).collect::<Vec<_>>().join(" | ")
        }
        DEVPROP_TYPE_BOOLEAN => format!("{}", b.first().is_some_and(|&v| v != 0)),
        DEVPROP_TYPE_BYTE | DEVPROP_TYPE_UINT16 | DEVPROP_TYPE_UINT32 | DEVPROP_TYPE_INT16 | DEVPROP_TYPE_INT32 => {
            as_uint(ty, b).map_or_else(|| hex(b), |v| format!("{v} (type {ty})"))
        }
        DEVPROP_TYPE_SBYTE => b.first().map_or_else(String::new, |&v| format!("{}", v as i8)),
        DEVPROP_TYPE_INT64 | DEVPROP_TYPE_UINT64 | DEVPROP_TYPE_FILETIME if b.len() >= 8 => {
            let mut raw = [0u8; 8];
            raw.copy_from_slice(&b[..8]);
            let v = u64::from_le_bytes(raw);
            if ty == DEVPROP_TYPE_FILETIME {
                format!("filetime, unix {:?}", filetime_to_unix(v))
            } else {
                format!("{v}")
            }
        }
        DEVPROP_TYPE_GUID => as_guid(ty, b).map(guid_string).unwrap_or_default(),
        _ => format!("type 0x{ty:x}, {} bytes: {}", b.len(), hex(b)),
    };
    if s.chars().count() > MAX {
        s.chars().take(MAX).collect::<String>() + "..."
    } else {
        s
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().take(48).map(|v| format!("{v:02x}")).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------------------------
// Kind
// ---------------------------------------------------------------------------------------------

/// Name keywords, matched against the lowercased name in table order (first hit wins, so
/// specific rows come before general ones). `Sub` is a substring, `Word` a whole token (split
/// on non-alphanumerics) for short words that would otherwise hit inside others
/// ("pen" in "open", "phone" in "headphone", "band" in "bandit").
enum Pat {
    Sub(&'static [&'static str]),
    Word(&'static [&'static str]),
}

const NAME_KINDS: &[(Kind, Pat)] = &[
    (Kind::Headphones, Pat::Sub(&["airpods max"])),
    (
        Kind::Earbuds,
        Pat::Sub(&["buds", "pods", "earphone", "wf-", "tws", "beats fit", "powerbeats"]),
    ),
    (
        Kind::Headphones,
        Pat::Sub(&["wh-", "headphone", "quietcomfort", "qc"]),
    ),
    (Kind::Keyboard, Pat::Sub(&["keyboard", "keychron", "mx keys"])),
    (Kind::Keyboard, Pat::Word(&["keys"])),
    (Kind::Mouse, Pat::Sub(&["mouse", "mx master", "mx anywhere"])),
    (
        Kind::Gamepad,
        Pat::Sub(&["controller", "gamepad", "dualsense", "dualshock", "xbox", "8bitdo"]),
    ),
    (Kind::Pen, Pat::Sub(&["stylus", "pencil"])),
    (Kind::Pen, Pat::Word(&["pen"])),
    (Kind::Watch, Pat::Sub(&["watch"])),
    (Kind::Watch, Pat::Word(&["band"])),
    (Kind::Speaker, Pat::Sub(&["speaker", "soundlink"])),
    (Kind::Speaker, Pat::Word(&["flip", "charge", "boom"])),
    (Kind::Phone, Pat::Sub(&["iphone", "galaxy s"])),
    (Kind::Phone, Pat::Word(&["phone", "pixel"])),
];

/// Kind from the device name alone; `Other` when no keyword matches.
fn kind_from_name(name: &str) -> Kind {
    let lower = name.to_lowercase();
    for (kind, pat) in NAME_KINDS {
        let hit = match pat {
            Pat::Sub(list) => list.iter().any(|k| lower.contains(k)),
            Pat::Word(list) => lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|t| list.contains(&t)),
        };
        if hit {
            return *kind;
        }
    }
    Kind::Other
}

/// Kind from the Class of Device parts. Assumes what Windows stores in
/// `Aep.Bluetooth.Cod.Major/Minor`: the major class (CoD bits 12..8) and the 6-bit minor
/// class (CoD bits 7..2, already shifted down). A minor above 0x3F can only be the raw low
/// CoD byte, so it is shifted down by 2 to be safe.
fn kind_from_cod(major: u32, minor: u32) -> Kind {
    let m = if minor > 0x3F { minor >> 2 } else { minor };
    match major {
        1 => Kind::Computer,
        2 => Kind::Phone,
        // Audio/Video: 1 wearable headset, 2 hands-free, 5 loudspeaker, 6 headphones,
        // 7 portable audio, 8 car audio, 10 hi-fi audio.
        4 => match m {
            1 | 2 => Kind::Headset,
            5 | 7 | 8 | 10 => Kind::Speaker,
            6 => Kind::Headphones,
            _ => Kind::Other,
        },
        // Peripheral: minor bits 5..4 = device kind (1 keyboard, 2 pointing, 3 combo),
        // bits 3..0 = subtype (1 joystick, 2 gamepad, 5 digitizer tablet).
        5 => match (m >> 4 & 3, m & 0xF) {
            (_, 1 | 2) => Kind::Gamepad,
            (_, 5) => Kind::Pen,
            (1 | 3, _) => Kind::Keyboard,
            (2, _) => Kind::Mouse,
            _ => Kind::Other,
        },
        7 => Kind::Watch,
        _ => Kind::Other,
    }
}

/// Kind from a Bluetooth LE GAP appearance value (category = value >> 6).
fn kind_from_appearance(a: u16) -> Kind {
    match a {
        0x03C1 => Kind::Keyboard,
        0x03C2 => Kind::Mouse,
        0x03C3 | 0x03C4 => Kind::Gamepad,
        0x03C5 | 0x03C7 => Kind::Pen,
        0x0841 => Kind::Speaker,
        0x0941 => Kind::Earbuds,
        0x0942 => Kind::Headset,
        0x0943 | 0x0944 => Kind::Headphones,
        _ => match a >> 6 {
            1 => Kind::Phone,
            2 => Kind::Computer,
            3 => Kind::Watch,
            _ => Kind::Other,
        },
    }
}

/// Best guess of what a device is: Class of Device first, then LE appearance, then the name.
/// The name overrides `Other` and refines a generic audio kind (many earbuds report the
/// headset / headphones class, and "AirPods Max" are headphones), but never turns an audio
/// device into a keyboard or the like.
pub fn kind_from(
    cod_major: Option<u32>,
    cod_minor: Option<u32>,
    appearance: Option<u16>,
    name: &str,
) -> Kind {
    let by_cod = cod_major.map_or(Kind::Other, |m| kind_from_cod(m, cod_minor.unwrap_or(0)));
    let base = match by_cod {
        Kind::Other => appearance.map_or(Kind::Other, kind_from_appearance),
        k => k,
    };
    let by_name = kind_from_name(name);
    match base {
        Kind::Other => by_name,
        Kind::Headset | Kind::Headphones
            if matches!(by_name, Kind::Earbuds | Kind::Headphones | Kind::Speaker) =>
        {
            by_name
        }
        k => k,
    }
}

// ---------------------------------------------------------------------------------------------
// Last known list, so the page and the overview card have the devices from the first frame
// ---------------------------------------------------------------------------------------------

/// Kinds in a fixed order, for the cache file.
const KINDS: [Kind; 12] = [
    Kind::Earbuds,
    Kind::Headphones,
    Kind::Headset,
    Kind::Speaker,
    Kind::Mouse,
    Kind::Keyboard,
    Kind::Gamepad,
    Kind::Pen,
    Kind::Phone,
    Kind::Watch,
    Kind::Computer,
    Kind::Other,
];

/// Cache file format version (first line).
const CACHE_HEAD: &str = "resmon-bt-cache 2";
/// Version 1 could hold random AirPods levels (scrambled messages read as levels).
const CACHE_HEAD_1: &str = "resmon-bt-cache 1";

fn cache_path() -> std::path::PathBuf {
    crate::util::data_dir().join("bluetooth-devices.txt")
}

/// One device as a tab-separated line (names never hold tabs or newlines; they are
/// replaced to be safe).
fn to_line(d: &BtDevice) -> String {
    let o = |v: Option<u8>| v.map_or(String::new(), |v| v.to_string());
    let b = |v: bool| if v { "1" } else { "0" };
    let k = KINDS.iter().position(|k| *k == d.kind).unwrap_or(KINDS.len() - 1);
    [
        d.id.replace(['\t', '\n', '\r'], " "),
        d.name.replace(['\t', '\n', '\r'], " "),
        k.to_string(),
        b(d.connected).into(),
        o(d.battery),
        o(d.left),
        o(d.right),
        o(d.case),
        d.charging.map_or(String::new(), |c| b(c).into()),
        b(d.le).into(),
        b(d.classic).into(),
        d.last_seen.map_or(String::new(), |v| v.to_string()),
        b(d.hands_free_off).into(),
        b(d.receiver).into(),
        d.addr.map_or(String::new(), |v| format!("{v:x}")),
        b(d.mic_off).into(),
        b(d.hands_free_idle).into(),
        d.sony.map_or(String::new(), |v| format!("{v:032x}")),
        d.levels_at.map_or(String::new(), |v| v.to_string()),
        d.case_at.map_or(String::new(), |v| v.to_string()),
        d.parts.iter().map(|p| p.map_or('-', |c| if c { '1' } else { '0' })).collect(),
    ]
    .join("\t")
}

fn from_line(l: &str) -> Option<BtDevice> {
    let f: Vec<&str> = l.split('\t').collect();
    if f.len() < 17 || f[1].is_empty() {
        return None;
    }
    let pct = |s: &str| s.parse::<u8>().ok().filter(|v| *v <= MAX_PCT);
    let b = |s: &str| s == "1";
    Some(BtDevice {
        id: f[0].into(),
        name: f[1].into(),
        kind: f[2].parse::<usize>().ok().and_then(|k| KINDS.get(k).copied()).unwrap_or_default(),
        connected: b(f[3]),
        battery: pct(f[4]),
        left: pct(f[5]),
        right: pct(f[6]),
        case: pct(f[7]),
        charging: if f[8].is_empty() { None } else { Some(b(f[8])) },
        le: b(f[9]),
        classic: b(f[10]),
        last_seen: f[11].parse().ok(),
        hands_free_off: b(f[12]),
        receiver: b(f[13]),
        addr: u64::from_str_radix(f[14], 16).ok(),
        mic_off: b(f[15]),
        hands_free_idle: b(f[16]),
        sony: f.get(17).and_then(|v| u128::from_str_radix(v, 16).ok()),
        nearby: false,
        levels_at: f.get(18).and_then(|v| v.parse().ok()),
        case_at: f.get(19).and_then(|v| v.parse().ok()),
        parts: {
            let mut p = [None; 3];
            for (p, c) in p.iter_mut().zip(f.get(20).copied().unwrap_or("").chars()) {
                *p = match c {
                    '1' => Some(true),
                    '0' => Some(false),
                    _ => None,
                };
            }
            p
        },
    })
}

fn cache_text(list: &[BtDevice]) -> String {
    let mut t = String::from(CACHE_HEAD);
    for d in list {
        t.push('\n');
        t.push_str(&to_line(d));
    }
    t
}

fn parse_cache(t: &str) -> Vec<BtDevice> {
    let mut lines = t.lines();
    let old = match lines.next() {
        Some(CACHE_HEAD) => false,
        Some(CACHE_HEAD_1) => true,
        _ => return Vec::new(),
    };
    let mut v: Vec<BtDevice> = lines.filter_map(from_line).collect();
    if old {
        for d in v.iter_mut().filter(|d| super::btmod::is_apple(d)) {
            (d.left, d.right, d.case, d.battery, d.charging) = (None, None, None, None, None);
            (d.levels_at, d.case_at) = (None, None);
        }
    }
    v
}

/// The list the last run saw (empty when there is none).
pub fn load_cache() -> Vec<BtDevice> {
    std::fs::read_to_string(cache_path()).map(|t| parse_cache(&t)).unwrap_or_default()
}

fn save_cache(list: &[BtDevice]) {
    let _ = std::fs::write(cache_path(), cache_text(list));
}

// ---------------------------------------------------------------------------------------------
// Background reader
// ---------------------------------------------------------------------------------------------

#[derive(Default)]
struct ReaderState {
    /// A read is wanted (true while one is queued, not while one runs).
    job: bool,
    done: Option<Arc<Vec<BtDevice>>>,
}

type Shared = Arc<(Mutex<ReaderState>, Condvar)>;

/// Runs [`read`] on a thread of its own, so a slow Device Query never holds the sensor
/// thread (and with it every number on screen). Cheap until the first `request`.
#[derive(Default)]
pub struct BtReader {
    s: Option<Shared>,
    latest: Arc<Vec<BtDevice>>,
    /// The cache was looked at.
    primed: bool,
}

impl BtReader {
    /// Ask for a fresh read. Never blocks; repeated asks while one runs collapse into one.
    pub fn request(&mut self) {
        let s = self.s.get_or_insert_with(spawn);
        let (m, cv) = &**s;
        m.lock().unwrap_or_else(|e| e.into_inner()).job = true;
        cv.notify_one();
    }

    /// The newest finished read; until the first one lands, the list the last run saw
    /// (so Bluetooth is on screen from the app's first frame).
    pub fn latest(&mut self) -> Arc<Vec<BtDevice>> {
        if !self.primed {
            self.primed = true;
            if self.latest.is_empty() && std::env::var_os("RESMON_BT_DEMO").is_none() {
                self.latest = Arc::new(load_cache());
            }
        }
        if let Some(s) = &self.s {
            if let Some(d) = s.0.lock().unwrap_or_else(|e| e.into_inner()).done.take() {
                self.latest = d;
            }
        }
        self.latest.clone()
    }

    /// Forget the last read (the module was turned off).
    pub fn clear(&mut self) {
        if let Some(s) = &self.s {
            s.0.lock().unwrap_or_else(|e| e.into_inner()).done = None;
        }
        self.latest = Arc::default();
        self.primed = true;
    }
}

fn spawn() -> Shared {
    let s: Shared = Arc::default();
    let t = s.clone();
    let _ = std::thread::Builder::new().name("bt-reader".into()).spawn(move || {
        let (m, cv) = &*t;
        let mut logi = super::logi::Logi::default();
        let mut helper = super::btmod::Helper::default();
        let mut sony = super::sony::Sony::default();
        // Receiver devices' levels from the last run, if it was recent.
        let recent = std::fs::metadata(cache_path()).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() < 6 * 3600);
        if recent {
            logi.seed(
                load_cache()
                    .into_iter()
                    .filter(|d| d.receiver && d.battery.is_some())
                    .map(|d| super::logi::LogiDev { key: String::new(), name: d.name, kind: d.kind, battery: d.battery, charging: d.charging, container: None, receiver: true, raw: String::new() })
                    .collect(),
            );
        }
        let demo_env = std::env::var_os("RESMON_BT_DEMO").is_some();
        // Last levels read per device, so a level that stops coming (earbuds back in the
        // closed case, the case with both buds out, a device switched off) stays on screen
        // with its time instead of going blank. Seeded from the saved list.
        let mut kept: HashMap<String, Kept> = if demo_env { HashMap::new() } else { seed_kept(&load_cache(), cache_age()) };
        let mut saved_at = std::time::Instant::now();
        // The last read before the helper's levels went in, and what was published from it:
        // new AirPods levels go out within seconds instead of waiting for the next read.
        let mut base: Vec<BtDevice> = Vec::new();
        let mut shown: Vec<BtDevice> = Vec::new();
        // What the saved list holds (levels that arrive between reads go in on the next read).
        let mut saved: Vec<BtDevice> = Vec::new();
        let mut asked = std::time::Instant::now();
        loop {
            {
                let mut st = m.lock().unwrap_or_else(|e| e.into_inner());
                while !st.job {
                    let live = helper.running() || sony.running();
                    let wait = if live { HELPER_POLL } else { IDLE_STOP };
                    let (g, _) = cv.wait_timeout(st, wait).unwrap_or_else(|e| e.into_inner());
                    st = g;
                    if st.job || !live {
                        continue;
                    }
                    drop(st);
                    if helper.running() && !super::btmod::allowed() {
                        // Switched off or removed on the Modules page: stop it now.
                        helper.tick(false);
                    } else if asked.elapsed() >= IDLE_STOP {
                        // Nobody looked for a while (Monitor closed): stop the helper's BLE scan
                        // and close Sony's channels.
                        helper.tick(false);
                        sony.tick(&[]);
                    } else {
                        let list = finish(base.clone(), &helper.readings(), &sony.levels(), &mut kept);
                        if list != shown {
                            shown = list.clone();
                            m.lock().unwrap_or_else(|e| e.into_inner()).done = Some(Arc::new(list));
                        }
                    }
                    st = m.lock().unwrap_or_else(|e| e.into_inner());
                }
                st.job = false;
                asked = std::time::Instant::now();
            }
            let t0 = std::time::Instant::now();
            // CI: RESMON_BT_SLOW_MS makes each read take that long, like a PC whose Device
            // Query waits on network discovery (the v2.22.0-v2.23.0 freeze), so the startup
            // guard can prove nothing else waits for it.
            if let Some(ms) = std::env::var("RESMON_BT_SLOW_MS").ok().and_then(|v| v.parse::<u64>().ok()) {
                std::thread::sleep(std::time::Duration::from_millis(ms.min(120_000)));
            }
            // CI has no Bluetooth radio: RESMON_BT_DEMO fills the page with example devices.
            let list = if demo_env {
                demo()
            } else {
                let list = read_with(&mut logi);
                // Always listen while the page reads: nearby earbuds (AirPods, Fast Pair) are
                // heard whether or not they are paired.
                helper.tick(true);
                // Every connected Sony device: its channel also has the case.
                let wanted: Vec<(u64, u128)> = list.iter().filter(|d| d.connected).filter_map(|d| Some((d.addr?, d.sony?))).collect();
                sony.tick(&wanted);
                base = list.clone();
                let list = finish(list, &helper.readings(), &sony.levels(), &mut kept);
                // An empty read can be the radio still starting: keep the last list then.
                // Also once a minute while levels are live, so their times stay current.
                let paired: Vec<BtDevice> = list.iter().filter(|d| !d.nearby).cloned().collect();
                if !paired.is_empty() && (paired != saved || saved_at.elapsed().as_secs() >= 60) {
                    save_cache(&stamped(&paired, &kept));
                    saved = paired;
                    saved_at = std::time::Instant::now();
                }
                shown = list.clone();
                list
            };
            let ms = t0.elapsed().as_secs_f32() * 1000.0;
            crate::perf::record("bluetooth", ms);
            if ms >= SLOW_READ_MS {
                crate::util::diag(&format!("slow: bluetooth read {ms:.0} ms ({} devices)", list.len()));
            }
            m.lock().unwrap_or_else(|e| e.into_inner()).done = Some(Arc::new(list));
        }
    });
    s
}

/// What the reader keeps of a device's last levels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Kept {
    battery: Option<u8>,
    left: Option<u8>,
    right: Option<u8>,
    /// When battery / left / right were last read (unix seconds).
    at: u64,
    case: Option<u8>,
    case_at: u64,
    /// Left, case and right charging at `at`.
    parts: [Option<bool>; 3],
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// When the saved list was written (unix seconds), for its entries that carry no time.
fn cache_age() -> u64 {
    std::fs::metadata(cache_path())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

/// The kept levels from the saved list. Only levels that came from a live source go in:
/// per-bud levels, or a connected device's level (Windows keeps a stale one for others).
fn seed_kept(list: &[BtDevice], written: u64) -> HashMap<String, Kept> {
    let mut m = HashMap::new();
    for d in list.iter().filter(|d| !d.nearby && !d.receiver) {
        let lr = d.left.is_some() || d.right.is_some();
        let mut k = Kept::default();
        if lr || (d.connected && d.battery.is_some()) || d.levels_at.is_some() {
            k.battery = d.battery;
            k.left = d.left;
            k.right = d.right;
            k.at = d.levels_at.unwrap_or(written);
            k.parts = d.parts;
        }
        if let Some(c) = d.case {
            k.case = Some(c);
            k.case_at = d.case_at.unwrap_or(written);
        }
        if k != Kept::default() {
            m.insert(d.id.clone(), k);
        }
    }
    m
}

/// Live levels go into `kept`; a level that is not live now comes back from `kept` with the
/// time it was read (`levels_at`, `case_at`).
fn remember(list: &mut [BtDevice], kept: &mut HashMap<String, Kept>, now: u64) {
    for d in list.iter_mut().filter(|d| !d.nearby && !d.receiver) {
        let k = kept.entry(d.id.clone()).or_default();
        let lr = d.left.is_some() || d.right.is_some();
        // Windows keeps the last level of a device that went away: not live.
        let live = lr || (d.connected && d.battery.is_some());
        if live {
            (k.battery, k.left, k.right, k.at) = (d.battery, d.left, d.right, now);
            k.parts = d.parts;
        } else if k.at > 0 && (k.left.is_some() || k.right.is_some() || k.battery.is_some()) {
            // Per-bud levels beat Windows' stale single level; a single level only fills a gap.
            if k.left.is_some() || k.right.is_some() || d.battery.is_none() {
                d.left = k.left;
                d.right = k.right;
                d.battery = k.battery.or(d.battery);
                d.levels_at = Some(k.at);
                d.parts = k.parts;
            } else if d.battery == k.battery {
                // Windows' kept level is the one read then: say when.
                d.levels_at = Some(k.at);
            }
        }
        if let Some(c) = d.case {
            (k.case, k.case_at) = (Some(c), now);
        } else if let Some(c) = k.case {
            d.case = Some(c);
            d.case_at = Some(k.case_at);
        }
    }
}

/// The list as saved: each level with the time it was read.
fn stamped(list: &[BtDevice], kept: &HashMap<String, Kept>) -> Vec<BtDevice> {
    list.iter()
        .map(|d| {
            let mut d = d.clone();
            if let Some(k) = kept.get(&d.id) {
                if k.at > 0 {
                    d.levels_at = Some(k.at);
                }
                if d.case.is_some() && k.case_at > 0 {
                    d.case_at = Some(k.case_at);
                }
            }
            d
        })
        .collect()
}

/// A read with everything the reader thread adds: the helper's and Sony's levels, the last
/// levels of devices that went quiet, and the unpaired devices heard nearby (listed last).
fn finish(mut list: Vec<BtDevice>, readings: &[super::btmod::Reading], sony: &HashMap<u64, super::sony::Level>, kept: &mut HashMap<String, Kept>) -> Vec<BtDevice> {
    // Sony first: Fast Pair readings are matched against the levels it put on.
    apply_sony(&mut list, sony);
    let used = super::btmod::apply(&mut list, readings);
    let near = super::btmod::nearby(&list, readings, &used);
    remember(&mut list, kept, unix_now());
    list.extend(near);
    sort(&mut list);
    list
}

/// The helper module stops when no read was asked for this long.
const IDLE_STOP: std::time::Duration = std::time::Duration::from_secs(120);

/// While the helper runs, its new levels are published this often between reads.
const HELPER_POLL: std::time::Duration = std::time::Duration::from_secs(2);

/// A Bluetooth read slower than this is logged to diagnostics.log (a sleeping Logitech
/// mouse alone takes 0.5-2 s to not answer; that is normal and off the sensor thread).
const SLOW_READ_MS: f32 = 3000.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// A receiver device's HID container is the receiver's, not the paired entry's: the
    /// name still puts the level on the paired MX Master 4 (Rajhans's PC).
    #[test]
    fn logi_level_lands_by_name() {
        let mut list = vec![
            BtDevice { id: "{a93671a9-81a6-56dc-bc44-c4a734def258}".into(), name: "MX Master 3".into(), kind: Kind::Mouse, le: true, ..Default::default() },
            BtDevice { id: "{dfce2314-8510-5755-bac4-74723b42e6ae}".into(), name: "MX Master 4".into(), kind: Kind::Mouse, le: true, ..Default::default() },
        ];
        let l = super::super::logi::LogiDev {
            key: "k".into(),
            name: "MX Master 4".into(),
            kind: Kind::Mouse,
            battery: Some(80),
            charging: Some(false),
            container: Some(0xc945480a_113c_11f1_b8f6_acf23c355028),
            receiver: true,
            raw: String::new(),
        };
        merge_logi(&mut list, vec![l]);
        assert_eq!(list.len(), 2);
        assert_eq!((list[1].battery, list[1].connected, list[1].receiver), (Some(80), true, true));
        assert_eq!(list[0].battery, None);
    }

    /// The cache brings back every field the page and the fix button use.
    /// A case level read once stays, with its time, while the buds are out of the case; a
    /// device that went quiet keeps its last per-bud levels with their time.
    #[test]
    fn levels_are_kept_with_their_time() {
        let mut kept = HashMap::new();
        let buds = |l: Option<u8>, c: Option<u8>| BtDevice { id: "{buds}".into(), name: "WF-C710N".into(), kind: Kind::Earbuds, connected: true, left: l, right: l, case: c, ..Default::default() };
        let mut list = vec![buds(Some(80), Some(60))];
        remember(&mut list, &mut kept, 1000);
        assert_eq!((list[0].case, list[0].case_at, list[0].levels_at), (Some(60), None, None));
        // Both buds out: the case answers nothing.
        let mut list = vec![buds(Some(78), None)];
        remember(&mut list, &mut kept, 1300);
        assert_eq!((list[0].left, list[0].case, list[0].case_at, list[0].levels_at), (Some(78), Some(60), Some(1000), None));
        // Back in the closed case: disconnected, nothing live.
        let mut gone = buds(None, None);
        gone.connected = false;
        let mut list = vec![gone.clone()];
        remember(&mut list, &mut kept, 5000);
        assert_eq!((list[0].left, list[0].right, list[0].levels_at, list[0].case), (Some(78), Some(78), Some(1300), Some(60)));
        // Saved and read back on the next start: same levels, same times.
        let saved = stamped(&list, &kept);
        let back = parse_cache(&cache_text(&saved));
        let mut kept2 = seed_kept(&back, 9000);
        let mut list = vec![gone];
        remember(&mut list, &mut kept2, 9500);
        assert_eq!((list[0].left, list[0].levels_at, list[0].case, list[0].case_at), (Some(78), Some(1300), Some(60), Some(1000)));
        // A disconnected device with only Windows' stale level is left alone.
        let mut m = vec![BtDevice { id: "{m}".into(), battery: Some(40), ..Default::default() }];
        remember(&mut m, &mut kept, 9500);
        assert_eq!((m[0].battery, m[0].levels_at), (Some(40), None));
    }

    #[test]
    fn cache_round_trip() {
        let a = BtDevice {
            id: "{0802715a-5c74-565c-ba3d-24cc7f9b3eee}".into(),
            name: "WF-C510".into(),
            kind: Kind::Earbuds,
            connected: true,
            battery: Some(70),
            classic: true,
            last_seen: Some(1_795_906_829),
            addr: Some(0x00a4_1c91_1b47),
            hands_free_idle: true,
            ..Default::default()
        };
        let b = BtDevice { name: "Rajhans\u{2019}s AirPods\tPro".into(), kind: Kind::Earbuds, left: Some(85), right: Some(95), case: Some(100), charging: Some(false), ..Default::default() };
        let m = BtDevice { name: "MX Master 4".into(), kind: Kind::Mouse, le: true, receiver: true, ..Default::default() };
        let back = parse_cache(&cache_text(&[a.clone(), b.clone(), m.clone()]));
        assert_eq!(back.len(), 3);
        assert_eq!(back[0], a);
        assert_eq!(back[1].name, "Rajhans\u{2019}s AirPods Pro");
        assert_eq!((back[1].left, back[1].right, back[1].case, back[1].charging), (Some(85), Some(95), Some(100), Some(false)));
        assert_eq!(back[2], m);
        assert!(parse_cache("something else\nx").is_empty());
        // Charging flags of each part survive; a list from before them reads as "not said".
        let c = BtDevice { name: "WF-C710N".into(), kind: Kind::Earbuds, left: Some(10), right: Some(10), case: Some(100), levels_at: Some(9), parts: [Some(true), None, Some(false)], ..Default::default() };
        assert_eq!(parse_cache(&cache_text(&[c.clone()]))[0].parts, c.parts);
        let old = cache_text(&[c.clone(), b.clone()]).replace(CACHE_HEAD, CACHE_HEAD_1);
        let old: String = old.lines().map(|l| l.rsplit_once('\t').map_or(l.to_string(), |x| x.0.to_string())).collect::<Vec<_>>().join("\n");
        let back = parse_cache(&old);
        assert_eq!((back[0].left, back[0].parts), (Some(10), [None; 3]));
        assert_eq!((back[1].left, back[1].case), (None, None), "AirPods levels from before could be random: dropped");
    }

    /// Earbuds that went quiet keep the charging flags of their last message, marked as old.
    #[test]
    fn charging_flags_are_kept_with_their_time() {
        let mut kept = HashMap::new();
        let on = BtDevice { id: "{b}".into(), connected: true, left: Some(10), right: Some(10), case: Some(100), parts: [Some(true), Some(false), Some(true)], ..Default::default() };
        let mut l = vec![on.clone()];
        remember(&mut l, &mut kept, 1000);
        assert_eq!((l[0].parts, l[0].levels_at), (on.parts, None), "live");
        // The lid closes: the earbuds drop off.
        let mut l = vec![BtDevice { id: "{b}".into(), ..Default::default() }];
        remember(&mut l, &mut kept, 1300);
        assert_eq!((l[0].parts, l[0].levels_at, l[0].left), (on.parts, Some(1000), Some(10)));
        // Back on, out of the case: the new flags win.
        let mut l = vec![BtDevice { parts: [Some(false), None, Some(false)], ..on.clone() }];
        remember(&mut l, &mut kept, 1400);
        assert_eq!(l[0].parts, [Some(false), None, Some(false)]);
    }

    /// Sony's flags land on their own part.
    #[test]
    fn sony_flags_per_part() {
        let mut l = vec![BtDevice { addr: Some(7), connected: true, ..Default::default() }];
        let lv = super::super::sony::Level { left: Some(50), right: Some(60), case: Some(70), charging: Some(true), parts: [Some(true), Some(true), Some(false)], single: None };
        apply_sony(&mut l, &HashMap::from([(7, lv)]));
        assert_eq!(l[0].parts, [Some(true), Some(true), Some(false)]);
        assert_eq!((l[0].left, l[0].case, l[0].right), (Some(50), Some(70), Some(60)));
    }

    /// Startup guard: the Bluetooth query is narrowed to the two Bluetooth protocols, so it
    /// must not wait on network discovery. Prints which filter Windows took (CI log).
    #[test]
    fn device_query_is_quick() {
        let t = std::time::Instant::now();
        let paired = query_aeps(Filter::PairedBluetooth);
        let ms = t.elapsed().as_millis();
        println!("bluetooth query (paired + protocol filter): {ms} ms, {:?} endpoints", paired.as_ref().map(Vec::len));
        if paired.is_none() {
            let t = std::time::Instant::now();
            let proto = query_aeps(Filter::Bluetooth);
            println!("bluetooth query (protocol filter): {} ms, {:?} endpoints", t.elapsed().as_millis(), proto.as_ref().map(Vec::len));
        }
        assert!(ms < 1500, "Bluetooth device query took {ms} ms");
    }

    /// Asking for a read never waits for it.
    #[test]
    fn reader_never_blocks() {
        let mut r = BtReader::default();
        let t = std::time::Instant::now();
        for _ in 0..5 {
            r.request();
            let _ = r.latest();
        }
        assert!(t.elapsed().as_millis() < 50, "BtReader blocked for {} ms", t.elapsed().as_millis());
    }

    #[test]
    fn cod_headphones() {
        assert_eq!(kind_from(Some(4), Some(6), None, "Some Cans"), Kind::Headphones);
        assert_eq!(kind_from(Some(4), Some(1), None, "Jabra Talk"), Kind::Headset);
        // Headset class but named like buds.
        assert_eq!(kind_from(Some(4), Some(1), None, "Galaxy Buds2 Pro"), Kind::Earbuds);
        assert_eq!(kind_from(Some(4), Some(5), None, "JBL Go"), Kind::Speaker);
    }

    #[test]
    fn cod_peripherals() {
        // Windows gives the 6-bit minor; the raw CoD low byte is accepted too.
        assert_eq!(kind_from(Some(5), Some(0x10), None, "x"), Kind::Keyboard);
        assert_eq!(kind_from(Some(5), Some(0x20), None, "x"), Kind::Mouse);
        assert_eq!(kind_from(Some(5), Some(0x40), None, "x"), Kind::Keyboard);
        assert_eq!(kind_from(Some(5), Some(0x02), None, "x"), Kind::Gamepad);
        assert_eq!(kind_from(Some(5), Some(0x05), None, "x"), Kind::Pen);
        assert_eq!(kind_from(Some(2), Some(3), None, "x"), Kind::Phone);
        assert_eq!(kind_from(Some(1), Some(3), None, "x"), Kind::Computer);
        assert_eq!(kind_from(Some(7), Some(1), None, "x"), Kind::Watch);
    }

    #[test]
    fn le_earbud_appearance() {
        assert_eq!(kind_from(None, None, Some(0x0941), "Whatever"), Kind::Earbuds);
        assert_eq!(kind_from(None, None, Some(0x0943), "Whatever"), Kind::Headphones);
        assert_eq!(kind_from(None, None, Some(0x00C0), "Whatever"), Kind::Watch);
    }

    #[test]
    fn name_only() {
        assert_eq!(kind_from(None, None, None, "AirPods Pro"), Kind::Earbuds);
        assert_eq!(kind_from(None, None, None, "AirPods Max"), Kind::Headphones);
        assert_eq!(kind_from(None, None, None, "WH-1000XM5"), Kind::Headphones);
        assert_eq!(kind_from(None, None, None, "Open Thing"), Kind::Other);
        assert_eq!(kind_from(None, None, None, "Surface Pen"), Kind::Pen);
        assert_eq!(kind_from(None, None, None, "Logitech MX Keys"), Kind::Keyboard);
        assert_eq!(kind_from(None, None, None, "Xbox Wireless Controller"), Kind::Gamepad);
    }

    #[test]
    fn mouse_via_appearance() {
        assert_eq!(kind_from(None, None, Some(0x03C2), "BT-123"), Kind::Mouse);
        assert_eq!(kind_from(None, Some(2), Some(0x03C2), "BT-123"), Kind::Mouse);
    }

    #[test]
    fn unknown_is_other() {
        assert_eq!(kind_from(None, None, None, "XYZ-9000"), Kind::Other);
        assert_eq!(kind_from(Some(31), Some(0), Some(0), ""), Kind::Other);
    }

    #[test]
    fn filetime() {
        // 1970-01-01 and 2001-09-09 01:46:40 UTC (unix 1_000_000_000).
        assert_eq!(filetime_to_unix(116_444_736_000_000_000), Some(0));
        assert_eq!(filetime_to_unix(116_444_736_000_000_000 + 10_000_000_000_000_000), Some(1_000_000_000));
        assert_eq!(filetime_to_unix(0), None);
        assert_eq!(filetime_to_unix(1_000_000), None);
    }

    #[test]
    fn guid_text() {
        let g = 0x0123_4567_89ab_cdef_0123_4567_89ab_cdef_u128;
        assert_eq!(guid_string(g), "{01234567-89ab-cdef-0123-456789abcdef}");
    }

    #[test]
    fn merge_dual_mode() {
        let cid = 7u128;
        let classic = Aep {
            name: "Pods".into(),
            protocol: PROTO_CLASSIC,
            container: Some(cid),
            major: Some(4),
            minor: Some(6),
            last_seen: Some(10),
            ..Default::default()
        };
        let le = Aep {
            name: "Pods LE".into(),
            protocol: PROTO_LE,
            connected: true,
            container: Some(cid),
            last_seen: Some(20),
            ..Default::default()
        };
        let mut bat = Batteries::default();
        bat.by_cid.insert(cid, 55u8);
        let v = merge(vec![le, classic], &bat, &HashMap::new());
        assert_eq!(v.len(), 1);
        let d = &v[0];
        assert_eq!(d.name, "Pods");
        assert!(d.le && d.classic && d.connected);
        assert_eq!(d.battery, Some(55));
        assert_eq!(d.last_seen, Some(20));
        assert_eq!(d.kind, Kind::Earbuds);
    }

    #[test]
    fn colon_address() {
        assert_eq!(colon_addr(0x1406a780f2aa), "14:06:a7:80:f2:aa");
        assert_eq!(addr_from_aep_id(&format!("Bluetooth#Bluetoothac:f2:3c:35:50:28-{}", colon_addr(0x1406a780f2aa))), Some(0x1406a780f2aa));
    }

    #[test]
    fn addresses() {
        assert_eq!(addr_from_aep_id("Bluetooth#Bluetooth00:1a:7d:da:71:13-a4:c3:f0:11:22:33"), Some(0xA4C3F0112233));
        assert_eq!(addr_from_aep_id("BluetoothLE#BluetoothLE00:1a:7d:da:71:13-d1:e2:f3:a4:b5:c6"), Some(0xD1E2F3A4B5C6));
        assert_eq!(addr_from_aep_id("SWD\\MMDEVAPI\\x"), None);
        assert_eq!(addr_from_instance("BTHLE\\DEV_A4C3F0112233\\8&1A2B3C&0&A4C3F0112233"), Some(0xA4C3F0112233));
        assert_eq!(
            addr_from_instance("BTHENUM\\{0000111E-0000-1000-8000-00805F9B34FB}_VID&0002054C_PID&0E2F\\7&2D8A1A3F&0&ACBF71F1A2B3_C00000000"),
            Some(0xACBF71F1A2B3)
        );
        assert_eq!(addr_from_instance("HID\\{00001124-0000-1000-8000-00805F9B34FB}_VID&0002046D\\8&1&0&0000"), None);
    }

    #[test]
    fn battery_by_address() {
        let nodes = [BatNode { id: "BTHLE\\DEV_A4C3F0112233\\x".into(), container: Some(9), pct: 70 }];
        let b = Batteries::from_nodes(&nodes);
        assert_eq!(b.find(9, &[]), Some(70));
        assert_eq!(b.find(1, &[0xA4C3F0112233]), Some(70));
        assert_eq!(b.find(1, &[0x1]), None);
    }
}
