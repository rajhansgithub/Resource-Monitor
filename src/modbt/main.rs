//! `mod_bluetooth.exe`: the optional Bluetooth helper module of Resource Monitor.
//!
//! Listens to Bluetooth LE advertisements (passive, no pairing, no connection) for what
//! Windows itself never reads: AirPods and Beats broadcast each bud's and the case's level
//! and charging state in Apple's "proximity pairing" advertisement (manufacturer data,
//! company 0x004C, type 0x07). The levels come in steps of 10 %.
//!
//! Output: one JSON object per line on stdout, at most every 2 s per device and whenever
//! a value changes. The core app draws them; this process holds no UI. It exits when its
//! stdin closes (the app quit), and the app also keeps it in a kill-on-close job object.
//!
//! WinRT stays in this process, out of the taskbar app (see the module-system notes).

#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::io::Write;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Apple's Bluetooth SIG company id.
const APPLE: u16 = 0x004C;
/// Weaker than this is someone else's AirPods across the room.
const MIN_RSSI: i16 = -72;
/// A device's line is repeated at most this often when nothing changes.
const REPEAT: Duration = Duration::from_secs(10);
/// And never more often than this.
const MIN_GAP: Duration = Duration::from_secs(2);

/// One decoded proximity-pairing advertisement.
#[derive(Clone, Debug, PartialEq)]
struct Pods {
    model_id: u16,
    left: Option<u8>,
    right: Option<u8>,
    case: Option<u8>,
    charging_left: bool,
    charging_right: bool,
    charging_case: bool,
}

/// Decodes Apple manufacturer data (company id already stripped):
/// `[0x07, len, 0x01, model hi, model lo, status, pods, flags|case, lid, ...]`.
fn decode(b: &[u8]) -> Option<Pods> {
    if b.len() < 9 || b[0] != 0x07 {
        return None;
    }
    let model_id = u16::from_be_bytes([b[3], b[4]]);
    let status = b[5];
    // Bit 1 of the status's high nibble clear: the first pod nibble is the right bud.
    let flip = (status >> 4) & 0x02 == 0;
    let (hi, lo) = (b[6] >> 4, b[6] & 0x0F);
    let (l, r) = if flip { (hi, lo) } else { (lo, hi) };
    let charge = b[7] >> 4;
    let case = b[7] & 0x0F;
    let (cl, cr) = if flip { (0b0010, 0b0001) } else { (0b0001, 0b0010) };
    Some(Pods {
        model_id,
        left: level(l),
        right: level(r),
        case: level(case),
        charging_left: charge & cl != 0,
        charging_right: charge & cr != 0,
        charging_case: charge & 0b0100 != 0,
    })
}

/// A battery nibble: 0..=9 is that many tens (shown as the middle of the step), 10 full,
/// 15 unknown (in the closed case or out of range).
fn level(n: u8) -> Option<u8> {
    match n {
        0..=9 => Some(n * 10 + 5),
        10 => Some(100),
        _ => None,
    }
}

/// Product name for a model id.
fn model_name(id: u16) -> &'static str {
    match id {
        0x0220 => "AirPods",
        0x0F20 => "AirPods",
        0x1320 => "AirPods",
        0x1920 | 0x1B20 => "AirPods",
        0x0E20 => "AirPods Pro",
        0x1420 | 0x2420 => "AirPods Pro",
        0x0A20 | 0x1F20 => "AirPods Max",
        0x0B20 => "Powerbeats Pro",
        0x1220 => "Beats Fit Pro",
        0x1120 => "Beats Studio Buds",
        0x1620 => "Beats Studio Buds+",
        0x0520 => "BeatsX",
        0x1020 => "Beats Flex",
        0x0620 => "Beats Solo3",
        0x0920 => "Beats Studio3",
        0x0C20 => "Beats Solo Pro",
        0x1720 => "Beats Studio Pro",
        _ => "Apple headphones",
    }
}

fn opt(v: Option<u8>) -> String {
    v.map_or("null".into(), |v| v.to_string())
}

/// One output line.
fn json(p: &Pods, rssi: i16) -> String {
    format!(
        "{{\"v\":1,\"kind\":\"apple\",\"model\":\"{}\",\"model_id\":\"{:04x}\",\"left\":{},\"right\":{},\"case\":{},\"charging_left\":{},\"charging_right\":{},\"charging_case\":{},\"rssi\":{}}}",
        model_name(p.model_id),
        p.model_id,
        opt(p.left),
        opt(p.right),
        opt(p.case),
        p.charging_left,
        p.charging_right,
        p.charging_case,
        rssi
    )
}

#[derive(Default)]
struct Seen {
    last: HashMap<u16, (Pods, Instant)>,
}

impl Seen {
    /// The line to print for this advertisement, if any.
    fn offer(&mut self, p: Pods, rssi: i16) -> Option<String> {
        let now = Instant::now();
        let due = match self.last.get(&p.model_id) {
            Some((old, t)) => (old != &p && now.duration_since(*t) >= MIN_GAP) || now.duration_since(*t) >= REPEAT,
            None => true,
        };
        if !due {
            return None;
        }
        let line = json(&p, rssi);
        self.last.insert(p.model_id, (p, now));
        Some(line)
    }
}

#[cfg(windows)]
fn main() {
    use windows::Devices::Bluetooth::Advertisement::{
        BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher, BluetoothLEAdvertisementWatcherStatus,
        BluetoothLEScanningMode,
    };
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    // The app closing our stdin (or dying) ends us.
    std::thread::spawn(|| {
        let mut sink = String::new();
        while std::io::stdin().read_line(&mut sink).map_or(false, |n| n > 0) {
            sink.clear();
        }
        std::process::exit(0);
    });
    // SAFETY: once, for this thread; the watcher's callbacks run on the MTA pool.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let seen = Arc::new(Mutex::new(Seen::default()));
    println_flush("{\"v\":1,\"kind\":\"hello\"}");
    loop {
        let run = || -> windows::core::Result<BluetoothLEAdvertisementWatcher> {
            let w = BluetoothLEAdvertisementWatcher::new()?;
            w.SetScanningMode(BluetoothLEScanningMode::Passive)?;
            let seen = seen.clone();
            w.Received(&TypedEventHandler::new(move |_, args: &Option<BluetoothLEAdvertisementReceivedEventArgs>| {
                let Some(a) = args else { return Ok(()) };
                let rssi = a.RawSignalStrengthInDBm()?;
                if rssi < MIN_RSSI {
                    return Ok(());
                }
                let list = a.Advertisement()?.GetManufacturerDataByCompanyId(APPLE)?;
                for i in 0..list.Size()? {
                    let buf = list.GetAt(i)?.Data()?;
                    let n = buf.Length()? as usize;
                    if n == 0 || n > 64 {
                        continue;
                    }
                    let mut bytes = vec![0u8; n];
                    DataReader::FromBuffer(&buf)?.ReadBytes(&mut bytes)?;
                    if let Some(p) = decode(&bytes) {
                        let line = seen.lock().ok().and_then(|mut s| s.offer(p, rssi));
                        if let Some(line) = line {
                            println_flush(&line);
                        }
                    }
                }
                Ok(())
            }))?;
            w.Start()?;
            Ok(w)
        };
        match run() {
            Ok(w) => {
                // Runs until Bluetooth is turned off (status Aborted); then start again.
                while w.Status().map_or(false, |s| s == BluetoothLEAdvertisementWatcherStatus::Started || s == BluetoothLEAdvertisementWatcherStatus::Created) {
                    std::thread::sleep(Duration::from_secs(5));
                }
                let _ = w.Stop();
                println_flush("{\"v\":1,\"kind\":\"radio_off\"}");
            }
            Err(e) => println_flush(&format!("{{\"v\":1,\"kind\":\"error\",\"code\":{}}}", e.code().0)),
        }
        std::thread::sleep(Duration::from_secs(30));
    }
}

#[cfg(not(windows))]
fn main() {}

fn println_flush(s: &str) {
    let mut out = std::io::stdout().lock();
    // A closed pipe means the app is gone.
    if writeln!(out, "{s}").and_then(|_| out.flush()).is_err() {
        std::process::exit(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// AirPods Pro: left 90 % (9), right 70 % (7), case 50 % (5), case charging.
    #[test]
    fn airpods_pro() {
        // status 0x2B: high nibble 0x2 has bit 1 set -> not flipped: left = low nibble.
        let b = [0x07, 0x19, 0x01, 0x0E, 0x20, 0x2B, 0x79, 0x45, 0x00, 0x00];
        let p = decode(&b).unwrap();
        assert_eq!(model_name(p.model_id), "AirPods Pro");
        assert_eq!((p.left, p.right, p.case), (Some(95), Some(75), Some(55)));
        assert!(p.charging_case && !p.charging_left && !p.charging_right);
    }

    #[test]
    fn flipped_and_unknown() {
        // status 0x01: bit 1 of the high nibble clear -> flipped: left = high nibble.
        let b = [0x07, 0x19, 0x01, 0x14, 0x20, 0x01, 0xAF, 0x2F, 0x00];
        let p = decode(&b).unwrap();
        assert_eq!((p.left, p.right, p.case), (Some(100), None, None));
        assert!(p.charging_left && !p.charging_right);
    }

    #[test]
    fn rejects_other_types() {
        assert!(decode(&[0x10, 0x05, 0x01]).is_none());
        assert!(decode(&[0x07, 0x19]).is_none());
    }

    #[test]
    fn throttles() {
        let b = [0x07, 0x19, 0x01, 0x0E, 0x20, 0x2B, 0x79, 0x45, 0x00];
        let mut s = Seen::default();
        assert!(s.offer(decode(&b).unwrap(), -50).is_some());
        assert!(s.offer(decode(&b).unwrap(), -50).is_none());
    }

    #[test]
    fn line() {
        let b = [0x07, 0x19, 0x01, 0x0E, 0x20, 0x2B, 0x79, 0x45, 0x00];
        let l = json(&decode(&b).unwrap(), -50);
        assert!(l.contains("\"left\":95") && l.contains("\"model\":\"AirPods Pro\""));
    }
}
