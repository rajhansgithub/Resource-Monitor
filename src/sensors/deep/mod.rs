//! Deep per-device facts for the device detail pages (click a Monitor tile). Each module
//! reads one kind of device. Static facts are read once on a worker thread and cached
//! (`reader`); live values are cheap and read only while that device's page is on screen
//! (`live`).

pub mod battery;
pub mod bluetooth;
pub mod btaudio;
pub mod btmod;
pub mod cpu;
pub mod disk;
pub mod display;
pub mod etw;
pub mod etw_disk;
pub mod gpu;
pub mod live;
pub mod logi;
pub mod net;
pub mod reader;
pub mod refresh;
pub mod space;
pub mod sony;
pub mod speed;

#[cfg(test)]
mod tests {
    use super::Dev;

    #[test]
    fn keys() {
        assert_eq!(Dev::from_key("disk1"), Some(Dev::Disk(1)));
        assert_eq!(Dev::from_key("Display0"), Some(Dev::Display(0)));
        assert_eq!(Dev::from_key("cpu"), Some(Dev::Cpu));
        assert_eq!(Dev::from_key("diskx"), None);
        assert_eq!(Dev::from_key("bt"), Some(Dev::Bluetooth));
        assert_eq!(Dev::from_key("volc"), Some(Dev::Vol(b'C')));
        assert_eq!(Dev::from_key("d:"), Some(Dev::Vol(b'D')));
        assert_eq!(Dev::from_key("volcd"), None);
    }
}

use std::sync::Arc;

/// State of the per-app network byte counter (an ETW session, admin only).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AppNet {
    #[default]
    Off,
    Starting,
    On,
    /// Windows refused the trace session: the app is not elevated.
    NeedsAdmin,
    Failed,
}

/// A device with its own detail page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dev {
    Cpu,
    Mem,
    Gpu,
    /// PhysicalDrive number: a disk with no drive letter (a lettered disk has one page per volume).
    Disk(u32),
    /// One drive letter (b'C' = C:), on whatever physical disk it lives.
    Vol(u8),
    /// Index into `DeepStatic::screens`.
    Display(u32),
    Net,
    Battery,
    /// Paired Bluetooth devices (the Bluetooth module).
    Bluetooth,
}

impl Dev {
    /// From a short key ("cpu", "mem", "gpu", "disk0", "volc" or "c:", "display1", "net", "battery", "bt"): CI runs
    /// open a page with `RESMON_DEV`.
    pub fn from_key(k: &str) -> Option<Dev> {
        let k = k.trim().to_ascii_lowercase();
        Some(match k.as_str() {
            "cpu" => Dev::Cpu,
            "mem" | "memory" => Dev::Mem,
            "gpu" => Dev::Gpu,
            "net" | "network" => Dev::Net,
            "battery" => Dev::Battery,
            "bluetooth" | "bt" => Dev::Bluetooth,
            _ => {
                if let Some(c) = k.strip_prefix("vol").or_else(|| k.strip_suffix(':').filter(|c| c.len() == 1)) {
                    let b = *c.as_bytes().first()?;
                    if c.len() != 1 || !b.is_ascii_alphabetic() {
                        return None;
                    }
                    Dev::Vol(b.to_ascii_uppercase())
                } else if let Some(n) = k.strip_prefix("disk") {
                    Dev::Disk(n.parse().ok()?)
                } else {
                    Dev::Display(k.strip_prefix("display")?.parse().ok()?)
                }
            }
        })
    }
}

/// Health and extra facts of one physical drive.
#[derive(Clone, Debug, Default)]
pub struct DiskDeep {
    pub num: u32,
    pub health: Option<disk::Health>,
    pub extra: disk::DiskExtra,
}

/// Facts that change rarely, read on the deep reader thread while a device page is open.
#[derive(Clone, Debug, Default)]
pub struct DeepStatic {
    pub topo: Option<cpu::CpuTopo>,
    pub power: Option<cpu::PowerMode>,
    pub gpus: Vec<gpu::Adapter>,
    pub screens: Vec<display::Screen>,
    pub disks: Vec<DiskDeep>,
    pub adapters: Vec<net::AdapterFacts>,
    /// The app runs elevated (admin-only reads were tried).
    pub admin: bool,
}

impl DeepStatic {
    pub fn disk(&self, num: u32) -> Option<&DiskDeep> {
        self.disks.iter().find(|d| d.num == num)
    }
}

/// Live values of the open device page, sampled with the detail once a second.
#[derive(Clone, Debug, Default)]
pub struct DeepLive {
    /// The page these values are for.
    pub dev: Option<Dev>,
    pub st: Arc<DeepStatic>,
    // ---- CPU
    /// Effective clock per logical processor, MHz.
    pub core_mhz: Vec<f32>,
    /// Parked logical processors.
    pub parked: Vec<u32>,
    pub interrupt_pct: Option<f32>,
    pub dpc_pct: Option<f32>,
    pub ctx_switches: Option<f32>,
    pub queue: Option<f32>,
    // ---- GPU
    /// (pid, adapter LUID, dedicated bytes, shared bytes).
    pub gpu_mem: Vec<(u32, u64, u64, u64)>,
    /// (pid, adapter LUID, 3D engine %).
    pub gpu_3d: Vec<(u32, u64, f32)>,
    /// (adapter LUID, sensor data).
    pub gpu_perf: Vec<(u64, gpu::PerfData)>,
    // ---- display
    /// Measured refresh of the open screen, Hz (0 = not measured yet).
    pub measured_hz: f32,
    // ---- network
    pub ping: Option<net::PingState>,
    pub conns: Vec<net::Conn>,
    pub wifi: Option<net::WifiInfo>,
    /// Bytes per app (ETW, admin only), busiest first.
    pub app_net: Vec<etw::AppBytes>,
    pub app_net_state: AppNet,
    // ---- drive pages
    /// Disk bytes per app and drive letter (ETW, admin only), busiest first.
    pub vol_apps: Vec<etw_disk::VolApp>,
    pub vol_apps_state: AppNet,
    // ---- battery
    pub batteries: Vec<battery::Battery>,
    // ---- Bluetooth (read while the Monitor page is on screen and the module is on)
    /// Paired Bluetooth devices, connected first. Shared: the page copies it every tick.
    pub bt: Arc<Vec<bluetooth::BtDevice>>,
}
