//! Per-app disk bytes for each drive letter, from ETW: a real-time session on
//! `Microsoft-Windows-Kernel-Disk`, whose DiskRead / DiskWrite events carry the physical
//! drive number, the byte offset on it, the transfer size and the thread that issued the
//! I/O. The offset says which drive letter the bytes belong to (volume extents); the thread
//! says which app. ADMIN ONLY, like the network trace in `etw`: not elevated, `start`
//! reports `StartError::NeedsAdmin` and the page falls back to all-disk app totals.
//!
//! The session exists only while a drive page is open. The callback does one mutex lock
//! and one hash update per I/O, so even 20k IOPS stays far below 1% of a core.
//!
//! Provider facts (Kernel-Disk manifest, same layout as the classic DiskIo_TypeGroup1):
//! event 10 DiskRead, 11 DiskWrite; user data = DiskNumber u32, IrpFlags u32,
//! TransferSize u32, Reserved u32, ByteOffset u64, FileObject ptr, Irp ptr,
//! HighResResponseTime u64, IssuingThreadId u32. Pointers are 4 bytes in a 32-bit
//! header. The event header's ProcessId is whatever context completed the I/O, so the
//! issuing thread is mapped to its process instead (header PID only as a fallback).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::Etw::EVENT_RECORD;
use windows_sys::Win32::System::Threading::{GetProcessIdOfThread, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};

use super::etw::{lock, same_guid, Session, StartError};
use crate::sensors::hw::Extent;

const SESSION_NAME: &str = "ResourceMonitor-Disk";
/// Microsoft-Windows-Kernel-Disk {C7BDE69A-E1E0-4177-B6EF-283AD1525271}.
const KERNEL_DISK: GUID = GUID::from_u128(0xc7bde69a_e1e0_4177_b6ef_283ad1525271);
/// Every keyword: the events are filtered by id in the callback.
const KEYWORDS: u64 = u64::MAX;
/// EVENT_HEADER_FLAG_32_BIT_HEADER / _64_BIT_HEADER.
const FLAG_32: u16 = 0x20;
const FLAG_64: u16 = 0x40;
/// Forget thread-to-process answers this often (thread ids get reused).
const TID_CACHE_TAKES: u32 = 30;

/// Disk bytes per second of one app on one drive letter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VolApp {
    /// b'C'.
    pub letter: u8,
    pub pid: u32,
    pub read_bps: f64,
    pub write_bps: f64,
}

/// Bytes since the last `take` per (issuing thread, letter): (read, write, header pid).
type Acc = HashMap<(u32, u8), (u64, u64, u32)>;

struct Shared {
    ext: Vec<Extent>,
    acc: Mutex<Acc>,
}

/// A running per-letter disk trace. Dropping it stops the session.
pub struct DiskEtw {
    shared: Arc<Shared>,
    _session: Session,
    tids: HashMap<u32, Option<u32>>,
    takes: u32,
}

impl DiskEtw {
    /// Reads the volume extents and starts the session. `NeedsAdmin` when not elevated.
    pub fn start() -> Result<DiskEtw, StartError> {
        let shared = Arc::new(Shared { ext: crate::sensors::hw::vol_extents(), acc: Mutex::new(HashMap::with_capacity(64)) });
        let session = Session::open(SESSION_NAME, "etw-disk", &KERNEL_DISK, KEYWORDS, Arc::clone(&shared), on_event)?;
        Ok(DiskEtw { shared, _session: session, tids: HashMap::new(), takes: 0 })
    }

    /// Rates since the previous call (`elapsed_secs` apart), busiest first.
    pub fn take(&mut self, elapsed_secs: f64) -> Vec<VolApp> {
        let acc = std::mem::take(&mut *lock(&self.shared.acc));
        self.takes += 1;
        if self.takes >= TID_CACHE_TAKES {
            self.takes = 0;
            self.tids.clear();
        }
        let tids = &mut self.tids;
        rows(acc, elapsed_secs, |tid| *tids.entry(tid).or_insert_with(|| pid_of_thread(tid)))
    }
}

/// The process owning thread `tid` (None when it has exited or is out of reach).
fn pid_of_thread(tid: u32) -> Option<u32> {
    // SAFETY: plain open; the handle is closed below.
    let h = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, tid) };
    if h.is_null() {
        return None;
    }
    // SAFETY: valid thread handle.
    let pid = unsafe { GetProcessIdOfThread(h) };
    // SAFETY: handle from OpenThread.
    unsafe { CloseHandle(h) };
    (pid != 0).then_some(pid)
}

/// Turns accumulated bytes into per-(letter, pid) rates, busiest first. `pid_of` maps an
/// issuing thread to its process; unknown threads fall back to the header PID.
fn rows(acc: Acc, elapsed_secs: f64, mut pid_of: impl FnMut(u32) -> Option<u32>) -> Vec<VolApp> {
    let secs = if elapsed_secs.is_finite() && elapsed_secs > 0.0 { elapsed_secs } else { return Vec::new() };
    let mut by: HashMap<(u8, u32), (u64, u64)> = HashMap::new();
    for ((tid, letter), (r, w, hp)) in acc {
        let pid = if tid == 0 { hp } else { pid_of(tid).unwrap_or(hp) };
        let e = by.entry((letter, pid)).or_default();
        e.0 += r;
        e.1 += w;
    }
    let mut v: Vec<VolApp> = by.into_iter().map(|((letter, pid), (r, w))| VolApp { letter, pid, read_bps: r as f64 / secs, write_bps: w as f64 / secs }).collect();
    v.sort_by(|a, b| (b.read_bps + b.write_bps).total_cmp(&(a.read_bps + a.write_bps)).then(a.pid.cmp(&b.pid)));
    v
}

/// One parsed DiskRead / DiskWrite: (disk, bytes, offset, issuing thread).
fn parse(data: &[u8], ptr: usize) -> Option<(u32, u32, u64, Option<u32>)> {
    let u32_at = |o: usize| data.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let disk = u32_at(0)?;
    let size = u32_at(8)?;
    let off = u64::from_le_bytes(data.get(16..24)?.try_into().ok()?);
    let tid = u32_at(24 + 2 * ptr + 8);
    Some((disk, size, off, tid))
}

/// The letter whose extent holds byte `off` of drive `disk`.
fn letter_at(ext: &[Extent], disk: u32, off: u64) -> Option<u8> {
    ext.iter().find(|e| e.disk == disk && off >= e.start && off < e.start.saturating_add(e.len)).map(|e| e.letter)
}

/// Event record callback: runs on the "etw-disk" thread for every event.
unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    // SAFETY: ProcessTrace passes a valid record for the duration of the call.
    let Some(r) = (unsafe { rec.as_ref() }) else { return };
    let h = &r.EventHeader;
    if !same_guid(&h.ProviderId, &KERNEL_DISK) {
        return;
    }
    let write = match h.EventDescriptor.Id {
        10 => false,
        11 => true,
        _ => return,
    };
    if r.UserData.is_null() {
        return;
    }
    let ptr = if h.Flags & FLAG_32 != 0 {
        4
    } else if h.Flags & FLAG_64 != 0 {
        8
    } else {
        std::mem::size_of::<usize>()
    };
    // SAFETY: UserData points at UserDataLength readable bytes.
    let data = unsafe { std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize) };
    let Some((disk, size, off, tid)) = parse(data, ptr) else { return };
    // SAFETY: Context is the `Arc<Shared>` pointer set by `Session::open`, alive during ProcessTrace.
    let Some(sh) = (unsafe { (r.UserContext as *const Shared).as_ref() }) else { return };
    let Some(letter) = letter_at(&sh.ext, disk, off) else { return };
    let tid = tid.filter(|t| *t != 0).unwrap_or(h.ThreadId);
    let mut acc = lock(&sh.acc);
    let e = acc.entry((tid, letter)).or_insert((0, 0, h.ProcessId));
    if write {
        e.1 = e.1.saturating_add(u64::from(size));
    } else {
        e.0 = e.0.saturating_add(u64::from(size));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(disk: u32, size: u32, off: u64, tid: u32, ptr: usize) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&disk.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&size.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&off.to_le_bytes());
        d.extend(vec![0xABu8; ptr * 2]);
        d.extend_from_slice(&123u64.to_le_bytes());
        d.extend_from_slice(&tid.to_le_bytes());
        d
    }

    #[test]
    fn parses_both_pointer_sizes() {
        assert_eq!(parse(&event(1, 4096, 1 << 30, 77, 8), 8), Some((1, 4096, 1 << 30, Some(77))));
        assert_eq!(parse(&event(1, 4096, 1 << 30, 77, 4), 4), Some((1, 4096, 1 << 30, Some(77))));
        // Short record: no thread, still the bytes.
        let d = event(2, 512, 9, 5, 8);
        assert_eq!(parse(&d[..24], 8), Some((2, 512, 9, None)));
        assert_eq!(parse(&d[..20], 8), None);
    }

    #[test]
    fn offsets_map_to_letters() {
        let ext = [Extent { letter: b'C', disk: 1, start: 100, len: 1000 }, Extent { letter: b'D', disk: 1, start: 1100, len: 500 }, Extent { letter: b'E', disk: 0, start: 0, len: 50 }];
        assert_eq!(letter_at(&ext, 1, 100), Some(b'C'));
        assert_eq!(letter_at(&ext, 1, 1099), Some(b'C'));
        assert_eq!(letter_at(&ext, 1, 1100), Some(b'D'));
        assert_eq!(letter_at(&ext, 1, 1600), None);
        assert_eq!(letter_at(&ext, 0, 10), Some(b'E'));
        assert_eq!(letter_at(&ext, 2, 10), None);
    }

    #[test]
    fn rows_group_threads_by_process() {
        let mut acc = Acc::new();
        acc.insert((10, b'C'), (1000, 0, 4));
        acc.insert((11, b'C'), (0, 3000, 4));
        acc.insert((12, b'D'), (500, 0, 4));
        acc.insert((99, b'C'), (200, 0, 8));
        let pid = |t: u32| match t {
            10 | 11 => Some(500),
            12 => Some(600),
            _ => None,
        };
        let r = rows(acc, 2.0, pid);
        assert_eq!(r[0], VolApp { letter: b'C', pid: 500, read_bps: 500.0, write_bps: 1500.0 });
        assert_eq!(r[1], VolApp { letter: b'D', pid: 600, read_bps: 250.0, write_bps: 0.0 });
        // Thread gone: the header pid.
        assert_eq!(r[2], VolApp { letter: b'C', pid: 8, read_bps: 100.0, write_bps: 0.0 });
        assert!(rows(Acc::new(), 0.0, |_| None).is_empty());
    }
}
