//! Sony earbuds and headphones: left, right and case levels over Sony's own channel, the one
//! the Sony | Sound Connect app uses (an RFCOMM service, "MDR" protocol).
//!
//! Windows shows a Classic headset's level only once Hands-Free links, and many Sony earbuds
//! connect for music only, so Windows has none (Rajhans's WF-C510). Sony's channel answers
//! while only music is connected: no Hands-Free, no mic, no admin, nothing changed on the
//! earbuds. Only battery questions are sent.
//!
//! Wire format (Sony's app, confirmed by Gadgetbridge's real-device support):
//! `3E type seq len(4, BE) payload checksum 3C`, with 3C / 3D / 3E inside escaped as `3D`,
//! byte & !0x10. Type 0C = command, 01 = acknowledgement. Every command is acknowledged; the
//! acknowledgement's sequence number is the next one to send. Battery: set 1 asks `10 t`,
//! answers `11` / notifies `13`; set 2 asks `22 t`, answers `23` / notifies `25`. Type 0 one
//! battery, 1 left + right, 2 case; set 2 also has 8 / 9 / 10, the same three "with
//! thresholds", and newer earbuds (WF-C710N, WF-1000XM5) answer only those. Each level is
//! 0..=100 then a charging byte. The support list (`06 00`, answer `07 00 n functions`) says
//! which types a model has (functions 20 / 21 / 22 / 28 / 29 / 2A in set 2, 11 / 15 / 18 in
//! set 1); when it says nothing, every type is asked.
//!
//! One worker thread per connected Sony device holds the channel open, asks every 20 s and
//! takes the notifications (each change, at once) in between. The Bluetooth reader only reads
//! its results. The case answers 0 while both buds are out of it: that is "unknown", and the
//! reader keeps the last real case level with its time.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Sony's RFCOMM services: set 2 (newer models), set 1.
pub const SVC_V2: u128 = 0x956C7B26_D49A_4BA8_B03F_B17D393CB6E2;
pub const SVC_V1: u128 = 0x96CC203E_5068_46AD_B32D_E316F5E069BA;

const START: u8 = 0x3E;
const END: u8 = 0x3C;
const ESC: u8 = 0x3D;
const T_ACK: u8 = 0x01;
const T_CMD: u8 = 0x0C;
const T_CMD2: u8 = 0x0E;

/// Battery asked this often (Sony's app: 30 s); every change also arrives as a notification.
const ASK_EVERY: Duration = Duration::from_secs(20);
/// Wait for an acknowledgement, and resends (Sony's app: 750 ms, 10 times).
const ACK_WAIT: Duration = Duration::from_millis(750);
const RESENDS: u32 = 3;
/// After a failed or dropped channel, wait this long before trying again.
const RETRY: Duration = Duration::from_secs(60);
/// A level older than this is dropped.
const FRESH: Duration = Duration::from_secs(120);

/// What the earbuds last said.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Level {
    /// A single battery (headphones).
    pub single: Option<u8>,
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
    /// A bud (or the one battery) is charging.
    pub charging: Option<bool>,
    /// Left, case and right charging.
    pub parts: [Option<bool>; 3],
}

// ---------------------------------------------------------------------------------------------
// Frames (pure, tested)
// ---------------------------------------------------------------------------------------------

/// One frame with its escaping: `3E type seq len payload checksum 3C`.
pub fn encode(kind: u8, seq: u8, payload: &[u8]) -> Vec<u8> {
    let mut body = vec![kind, seq];
    body.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    body.extend_from_slice(payload);
    let sum = body.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    body.push(sum);
    let mut out = vec![START];
    for b in body {
        if matches!(b, START | END | ESC) {
            out.push(ESC);
            out.push(b & !0x10);
        } else {
            out.push(b);
        }
    }
    out.push(END);
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub kind: u8,
    pub seq: u8,
    pub payload: Vec<u8>,
}

/// Collects bytes from the channel and cuts them into checked frames.
#[derive(Default)]
pub struct Decoder {
    buf: Vec<u8>,
    inside: bool,
    esc: bool,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<Frame> {
        let mut out = Vec::new();
        for &b in bytes {
            if b == START {
                self.buf.clear();
                self.inside = true;
                self.esc = false;
            } else if !self.inside {
            } else if b == END {
                self.inside = false;
                out.extend(check(&self.buf));
                self.buf.clear();
            } else if b == ESC {
                self.esc = true;
            } else if self.esc {
                self.esc = false;
                self.buf.push(b | 0x10);
            } else {
                self.buf.push(b);
            }
            // A runaway frame (lost end byte): start over.
            if self.buf.len() > 4096 {
                self.buf.clear();
                self.inside = false;
            }
        }
        out
    }
}

/// An unescaped body (type .. checksum) to a frame, if its length and checksum hold.
fn check(b: &[u8]) -> Option<Frame> {
    if b.len() < 7 {
        return None;
    }
    let n = u32::from_be_bytes([b[2], b[3], b[4], b[5]]) as usize;
    if b.len() != 7 + n {
        return None;
    }
    let sum = b[..6 + n].iter().fold(0u8, |a, x| a.wrapping_add(*x));
    (sum == b[6 + n]).then(|| Frame { kind: b[0], seq: b[1], payload: b[6..6 + n].to_vec() })
}

/// The battery question for set 1 or 2 and a battery type (0 one, 1 left + right, 2 case;
/// set 2 also 8 / 9 / 10 with thresholds).
fn ask(v2: bool, t: u8) -> [u8; 2] {
    [if v2 { 0x22 } else { 0x10 }, t]
}

/// The support functions question (`06 00`).
const SUPPORT: [u8; 2] = [0x06, 0x00];

/// Every battery type of a set, left + right and case first, for a model whose support
/// list was not read.
fn all_types(v2: bool) -> Vec<u8> {
    if v2 {
        vec![1, 9, 2, 10, 0, 8]
    } else {
        vec![1, 2, 0]
    }
}

/// The battery types a support list (`07 00 n f..`) names, left + right and case first.
/// None when the payload is not a support list or names no battery.
pub fn battery_types(v2: bool, p: &[u8]) -> Option<Vec<u8>> {
    if p.len() < 3 || p[0] != 0x07 || p[1] != 0x00 {
        return None;
    }
    let n = usize::from(p[2]);
    // Set 2 lists (function, version) pairs, set 1 one byte per function.
    let funcs: Vec<u8> = if v2 { p[3..].chunks(2).take(n).map(|c| c[0]).collect() } else { p[3..].iter().take(n).copied().collect() };
    let map: &[(u8, u8)] = if v2 { &[(0x21, 1), (0x29, 9), (0x22, 2), (0x2A, 10), (0x20, 0), (0x28, 8)] } else { &[(0x15, 1), (0x18, 2), (0x11, 0)] };
    let types: Vec<u8> = map.iter().filter(|(f, _)| funcs.contains(f)).map(|x| x.1).collect();
    (!types.is_empty()).then_some(types)
}

/// Folds a battery answer or notification into `lv`; false when the payload is none.
pub fn take_battery(p: &[u8], lv: &mut Level) -> bool {
    let (Some(&cmd), Some(&t)) = (p.first(), p.get(1)) else { return false };
    if !matches!(cmd, 0x11 | 0x13 | 0x23 | 0x25) {
        return false;
    }
    let pct = |v: u8| (1..=100).contains(&v).then_some(v);
    // Set 2's threshold types (8, 9, 10) carry the same levels first.
    match t & 0x03 {
        0 if p.len() >= 4 => {
            lv.single = pct(p[2]);
            lv.charging = Some(p[3] == 1);
        }
        1 if p.len() >= 6 => {
            lv.left = pct(p[2]);
            lv.right = pct(p[4]);
            lv.charging = Some(p[3] == 1 || p[5] == 1);
            // A bud with no level said nothing about charging either.
            lv.parts[0] = lv.left.map(|_| p[3] == 1);
            lv.parts[2] = lv.right.map(|_| p[5] == 1);
        }
        2 if p.len() >= 3 => {
            lv.case = pct(p[2]);
            lv.parts[1] = lv.case.and_then(|_| p.get(3)).map(|c| *c == 1);
        }
        _ => return false,
    }
    true
}

// ---------------------------------------------------------------------------------------------
// Workers
// ---------------------------------------------------------------------------------------------

struct Worker {
    stop: Arc<AtomicBool>,
    level: Arc<Mutex<Option<(Level, Instant)>>>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The workers, kept by the Bluetooth reader thread.
#[derive(Default)]
pub struct Sony {
    workers: HashMap<u64, Worker>,
}

impl Sony {
    /// Run a worker for each of these (address, service) and stop the rest.
    pub fn tick(&mut self, wanted: &[(u64, u128)]) {
        self.workers.retain(|a, _| wanted.iter().any(|w| w.0 == *a));
        for &(addr, svc) in wanted {
            if self.workers.contains_key(&addr) {
                continue;
            }
            let w = Worker { stop: Arc::default(), level: Arc::default() };
            let (stop, level) = (w.stop.clone(), w.level.clone());
            let ok = std::thread::Builder::new().name("bt-sony".into()).spawn(move || run(addr, svc, &stop, &level)).is_ok();
            if ok {
                self.workers.insert(addr, w);
            }
        }
    }

    pub fn running(&self) -> bool {
        !self.workers.is_empty()
    }

    /// Fresh levels by address.
    pub fn levels(&self) -> HashMap<u64, Level> {
        self.workers
            .iter()
            .filter_map(|(a, w)| {
                let g = w.level.lock().ok()?;
                let (l, at) = (*g)?;
                (at.elapsed() < FRESH).then_some((*a, l))
            })
            .collect()
    }
}

fn run(addr: u64, svc: u128, stop: &AtomicBool, level: &Mutex<Option<(Level, Instant)>>) {
    let mut logged = false;
    while !stop.load(Ordering::Relaxed) {
        let r = session(addr, svc, stop, level);
        if !logged || r.is_ok() {
            crate::util::diag(&format!("sony channel {addr:012x}: {}", r.err().unwrap_or_else(|| "closed".into())));
            logged = true;
        }
        let until = Instant::now() + RETRY;
        while Instant::now() < until && !stop.load(Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

#[cfg(windows)]
fn session(addr: u64, svc: u128, stop: &AtomicBool, level: &Mutex<Option<(Level, Instant)>>) -> Result<(), String> {
    let s = net::Rfcomm::open(addr, svc)?;
    let v2 = svc == SVC_V2;
    let mut ch = Chan { s, dec: Decoder::default(), seq: 0, frames: Vec::new() };
    // Protocol init, as Sony's app does first.
    ch.command(&[0x00, 0x00])?;
    let types = ch.support(v2).unwrap_or_else(|| all_types(v2));
    let mut lv = Level::default();
    let mut next = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        if Instant::now() >= next {
            next = Instant::now() + ASK_EVERY;
            for &t in &types {
                // A model without that battery may not answer; the rest still count.
                let _ = ch.command(&ask(v2, t));
            }
        }
        ch.pump(Duration::from_millis(1000))?;
        let mut got = false;
        for f in ch.frames.drain(..) {
            let was = lv.parts;
            got |= take_battery(&f.payload, &mut lv);
            if was != lv.parts {
                // Proof of what the earbuds say about charging (left, case, right), with the raw answer.
                crate::util::diag(&format!("sony charging {addr:012x}: left {:?} case {:?} right {:?} ({})", lv.parts[0], lv.parts[1], lv.parts[2], hex(&f.payload)));
            }
        }
        if got {
            if let Ok(mut g) = level.lock() {
                *g = Some((lv, Instant::now()));
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn session(_: u64, _: u128, _: &AtomicBool, _: &Mutex<Option<(Level, Instant)>>) -> Result<(), String> {
    Err("not on Windows".into())
}

/// One-off look for the debug report: connect, ask the battery, print every frame for 4 s.
#[cfg(windows)]
pub fn probe(addr: u64, svc: u128) -> String {
    use std::fmt::Write;
    let mut o = String::new();
    let t = Instant::now();
    let s = match net::Rfcomm::open(addr, svc) {
        Ok(s) => s,
        Err(e) => return format!("    connect: {e} after {} ms\n", t.elapsed().as_millis()),
    };
    let _ = writeln!(o, "    connected in {} ms", t.elapsed().as_millis());
    let v2 = svc == SVC_V2;
    let mut ch = Chan { s, dec: Decoder::default(), seq: 0, frames: Vec::new() };
    let mut lv = Level::default();
    let r = ch.command(&[0x00, 0x00]);
    let _ = writeln!(o, "    init 00 00: {}", r.err().unwrap_or_else(|| "acknowledged".into()));
    let listed = ch.support(v2);
    let _ = writeln!(o, "    support 06 00: battery types {listed:?}");
    // Every type, so the report shows which ones this model answers.
    for t in all_types(v2) {
        let p = ask(v2, t);
        let r = ch.command(&p);
        let _ = writeln!(o, "    battery {}: {}", hex(&p), r.err().unwrap_or_else(|| "acknowledged".into()));
    }
    let until = Instant::now() + Duration::from_secs(4);
    while Instant::now() < until {
        if let Err(e) = ch.pump(Duration::from_millis(500)) {
            let _ = writeln!(o, "    read: {e}");
            break;
        }
    }
    for f in &ch.frames {
        let b = take_battery(&f.payload, &mut lv);
        let _ = writeln!(o, "    got type {:02x}: {}{}", f.kind, hex(&f.payload), if b { "  <- battery" } else { "" });
    }
    let _ = writeln!(o, "    levels: {lv:?}");
    o
}

#[cfg(not(windows))]
pub fn probe(_: u64, _: u128) -> String {
    String::new()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect::<Vec<_>>().join(" ")
}

/// The open channel with its framing state.
#[cfg(windows)]
struct Chan {
    s: net::Rfcomm,
    dec: Decoder,
    /// Sequence number of the next command (taken from the last acknowledgement).
    seq: u8,
    /// Commands from the earbuds (answers, notifications), acknowledged, not yet handled.
    frames: Vec<Frame>,
}

#[cfg(windows)]
impl Chan {
    /// Ask the support list and wait up to 1.5 s for it: the battery types this model has.
    /// The frames that came meanwhile stay for the caller.
    fn support(&mut self, v2: bool) -> Option<Vec<u8>> {
        self.command(&SUPPORT).ok()?;
        let until = Instant::now() + Duration::from_millis(1500);
        loop {
            if let Some(t) = self.frames.iter().find_map(|f| battery_types(v2, &f.payload)) {
                return Some(t);
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return None;
            }
            self.pump(left.min(Duration::from_millis(300))).ok()?;
        }
    }

    /// Send one command and wait for its acknowledgement.
    fn command(&mut self, payload: &[u8]) -> Result<(), String> {
        let f = encode(T_CMD, self.seq, payload);
        for _ in 0..=RESENDS {
            self.s.send(&f)?;
            let until = Instant::now() + ACK_WAIT;
            while Instant::now() < until {
                if let Some(seq) = self.pump(until.saturating_duration_since(Instant::now()))? {
                    self.seq = seq;
                    return Ok(());
                }
            }
        }
        Err("no acknowledgement".into())
    }

    /// Read what arrives within `wait`; acknowledge commands, keep them in `frames`.
    /// Returns the sequence number of an acknowledgement, if one came.
    fn pump(&mut self, wait: Duration) -> Result<Option<u8>, String> {
        let mut buf = [0u8; 512];
        let n = self.s.recv(&mut buf, wait)?;
        let mut ack = None;
        for f in self.dec.push(&buf[..n]) {
            match f.kind {
                T_ACK => ack = Some(f.seq),
                T_CMD | T_CMD2 => {
                    self.s.send(&encode(T_ACK, 1 - (f.seq & 1), &[]))?;
                    self.frames.push(f);
                }
                _ => {}
            }
        }
        Ok(ack)
    }
}

#[cfg(windows)]
mod net {
    use std::time::Duration;
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, SOCKADDR_BTH};
    use windows_sys::Win32::Networking::WinSock::{
        closesocket, connect, recv, send, setsockopt, socket, WSAGetLastError, WSAStartup, INVALID_SOCKET, SOCKADDR,
        SOCKET, SOCKET_ERROR, SOCK_STREAM, SOL_SOCKET, SO_RCVTIMEO, SO_SNDTIMEO, WSADATA, WSAETIMEDOUT,
    };

    pub struct Rfcomm(SOCKET);

    impl Drop for Rfcomm {
        fn drop(&mut self) {
            // SAFETY: the socket was opened by `open` and is closed once, here.
            unsafe { closesocket(self.0) };
        }
    }

    fn err(what: &str) -> String {
        // SAFETY: thread-local error read.
        format!("{what} failed ({})", unsafe { WSAGetLastError() })
    }

    impl Rfcomm {
        /// Connect to the service on that device (Windows looks the channel up by its id).
        pub fn open(addr: u64, svc: u128) -> Result<Rfcomm, String> {
            static INIT: std::sync::Once = std::sync::Once::new();
            INIT.call_once(|| {
                // SAFETY: zeroed out struct; WSAStartup fills it. Never cleaned up: lives as long as the app.
                let mut d: WSADATA = unsafe { std::mem::zeroed() };
                unsafe { WSAStartup(0x0202, &mut d) };
            });
            // SAFETY: plain socket creation.
            let s = unsafe { socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32) };
            if s == INVALID_SOCKET {
                return Err(err("socket"));
            }
            let r = Rfcomm(s);
            let sa = SOCKADDR_BTH { addressFamily: AF_BTH, btAddr: addr, serviceClassId: GUID::from_u128(svc), port: 0 };
            // SAFETY: `sa` is a valid SOCKADDR_BTH of the size given.
            let rc = unsafe { connect(s, (&sa as *const SOCKADDR_BTH).cast::<SOCKADDR>(), std::mem::size_of::<SOCKADDR_BTH>() as i32) };
            if rc == SOCKET_ERROR {
                return Err(err("connect"));
            }
            let ms: u32 = 2000;
            // SAFETY: a u32 timeout of the size given.
            unsafe { setsockopt(s, SOL_SOCKET, SO_SNDTIMEO, (&ms as *const u32).cast(), 4) };
            Ok(r)
        }

        pub fn send(&self, b: &[u8]) -> Result<(), String> {
            // SAFETY: `b` is valid for its length.
            let n = unsafe { send(self.0, b.as_ptr(), b.len() as i32, 0) };
            if n == SOCKET_ERROR || n as usize != b.len() {
                return Err(err("send"));
            }
            Ok(())
        }

        /// Bytes that arrive within `wait` (0 on timeout); an error when the channel closed.
        pub fn recv(&self, buf: &mut [u8], wait: Duration) -> Result<usize, String> {
            let ms = wait.as_millis().clamp(1, 60_000) as u32;
            // SAFETY: a u32 timeout of the size given; `buf` is valid for its length.
            unsafe {
                setsockopt(self.0, SOL_SOCKET, SO_RCVTIMEO, (&ms as *const u32).cast(), 4);
                let n = recv(self.0, buf.as_mut_ptr(), buf.len() as i32, 0);
                if n == SOCKET_ERROR {
                    return if WSAGetLastError() == WSAETIMEDOUT { Ok(0) } else { Err(err("recv")) };
                }
                if n == 0 {
                    return Err("closed by the earbuds".into());
                }
                Ok(n as usize)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sony's app's own acknowledgement constants.
    #[test]
    fn ack_frames() {
        assert_eq!(encode(T_ACK, 1, &[]), [0x3E, 0x01, 0x01, 0, 0, 0, 0, 0x02, 0x3C]);
        assert_eq!(encode(T_ACK, 0, &[]), [0x3E, 0x01, 0x00, 0, 0, 0, 0, 0x01, 0x3C]);
    }

    #[test]
    fn escapes_round_trip() {
        // 0x3C / 0x3D / 0x3E inside must be escaped and come back.
        let f = encode(T_CMD, 0, &[0x3C, 0x3D, 0x3E, 0x22]);
        assert!(!f[1..f.len() - 1].iter().any(|b| matches!(*b, 0x3C | 0x3E)));
        let mut d = Decoder::default();
        // Split across reads, with noise before.
        let mut got = d.push(&[0x00, 0x13]);
        got.extend(d.push(&f[..5]));
        got.extend(d.push(&f[5..]));
        assert_eq!(got, vec![Frame { kind: T_CMD, seq: 0, payload: vec![0x3C, 0x3D, 0x3E, 0x22] }]);
    }

    #[test]
    fn bad_checksum_dropped() {
        let mut f = encode(T_CMD, 1, &[0x23, 0x01, 80, 0, 70, 1]);
        let i = f.len() - 2;
        f[i] ^= 0x01;
        assert!(Decoder::default().push(&f).is_empty());
    }

    #[test]
    fn battery_answers() {
        let mut lv = Level::default();
        // Set 2, left 80 % not charging, right 70 % charging.
        assert!(take_battery(&[0x23, 0x01, 80, 0, 70, 1], &mut lv));
        assert_eq!((lv.left, lv.right, lv.charging), (Some(80), Some(70), Some(true)));
        assert_eq!(lv.parts, [Some(false), None, Some(true)], "each bud's own flag");
        // Case 50 % (set 2 notification), then the case on its cable.
        assert!(take_battery(&[0x25, 0x02, 50, 0], &mut lv));
        assert_eq!((lv.case, lv.parts[1]), (Some(50), Some(false)));
        assert!(take_battery(&[0x25, 0x0A, 50, 1, 30], &mut lv));
        assert_eq!(lv.parts, [Some(false), Some(true), Some(true)]);
        // Set 1, a missing right bud reports 0.
        assert!(take_battery(&[0x11, 0x01, 60, 0, 0, 0], &mut lv));
        assert_eq!((lv.left, lv.right), (Some(60), None));
        assert_eq!(lv.parts[2], None, "a bud that is not heard is not \"not charging\"");
        // Headphones: one battery.
        assert!(take_battery(&[0x23, 0x00, 45, 0], &mut lv));
        assert_eq!(lv.single, Some(45));
        // Not a battery message.
        assert!(!take_battery(&[0x01, 0x00, 0x40, 0x10], &mut lv));
    }

    #[test]
    fn support_lists() {
        // Set 2: (function, version) pairs; 29 and 2A = left + right and case with thresholds.
        assert_eq!(battery_types(true, &[0x07, 0x00, 4, 0x29, 0x01, 0x2A, 0x01, 0x61, 0x01, 0x58, 0x01]), Some(vec![9, 10]));
        assert_eq!(battery_types(true, &[0x07, 0x00, 2, 0x21, 0x00, 0x22, 0x00]), Some(vec![1, 2]));
        // Set 1: one byte per function.
        assert_eq!(battery_types(false, &[0x07, 0x00, 3, 0x11, 0x62, 0x15]), Some(vec![1, 0]));
        // No battery listed, or not a support list.
        assert_eq!(battery_types(true, &[0x07, 0x00, 1, 0x61, 0x01]), None);
        assert_eq!(battery_types(true, &[0x01, 0x00, 0x03, 0x00]), None);
        // Threshold answers carry the same levels first.
        let mut lv = Level::default();
        assert!(take_battery(&[0x23, 0x09, 72, 0, 68, 0, 30, 30], &mut lv));
        assert_eq!((lv.left, lv.right), (Some(72), Some(68)));
        assert!(take_battery(&[0x25, 0x0A, 55, 1, 30], &mut lv));
        assert_eq!(lv.case, Some(55));
    }

    #[test]
    fn questions() {
        assert_eq!(ask(true, 1), [0x22, 0x01]);
        assert_eq!(ask(false, 2), [0x10, 0x02]);
    }
}
