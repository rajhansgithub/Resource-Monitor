//! Deep per-device facts for the device detail pages (click a Monitor tile). Each module
//! reads one kind of device. Static facts are read once on a worker thread and cached
//! (`reader`); live values are cheap and read only while that device's page is on screen
//! (`live`).

pub mod addons;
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
pub mod smooth;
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
        assert_eq!(Dev::from_key("addons"), Some(Dev::Addons));
        assert_eq!(Dev::from_key("drives"), Some(Dev::Disk(0)));
    }

    /// An open page and the hover window's items are read together; the page's screen wins.
    #[test]
    fn needs_add_up() {
        use super::Needs;
        let hover = Needs { detail: true, gpu: true, bt: true, screen: Some(1), ..Needs::default() };
        let both = Needs::page(Dev::Display(0)).or(hover);
        assert!(both.gpu && both.bt && both.st && both.detail && !both.cpu && !both.ping);
        assert_eq!(both.screen, Some(0));
        assert_eq!(Needs::default().or(hover), hover);
        assert!(Needs::page(Dev::Net).ping && Needs::page(Dev::Net).app_net);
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
    /// The Drives page with PhysicalDrive `n` open (every drive is a card on it).
    Disk(u32),
    /// Index into `DeepStatic::screens`.
    Display(u32),
    Net,
    Battery,
    /// Paired Bluetooth devices (the Bluetooth module).
    Bluetooth,
    /// The Add-ons shelf (USB, mic and camera, thermal zones, restart needed).
    Addons,
}

impl Dev {
    /// From a short key ("cpu", "mem", "gpu", "disk0" or "drives", "display1", "net", "battery", "bt"): CI runs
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
            "addons" | "add-ons" => Dev::Addons,
            "drives" => Dev::Disk(0),
            _ => {
                if let Some(n) = k.strip_prefix("disk") {
                    Dev::Disk(n.parse().ok()?)
                } else {
                    Dev::Display(k.strip_prefix("display")?.parse().ok()?)
                }
            }
        })
    }
}

/// Deep facts to read on a sample: the open device page's, plus whatever the items picked for
/// the tray hover window show while it is open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    /// Something picked needs the Monitor detail at all.
    pub detail: bool,
    /// Per-core clocks, interrupts, queue.
    pub cpu: bool,
    /// GPU memory by app, fan, temperature.
    pub gpu: bool,
    /// Wi-Fi and connections.
    pub net: bool,
    /// The router / internet pinger.
    pub ping: bool,
    pub bat: bool,
    /// Bytes per app (ETW, admin only): network, drives.
    pub app_net: bool,
    pub app_disk: bool,
    /// Static facts (topology, drive health, screens, adapters).
    pub st: bool,
    /// Measure this screen's refresh.
    pub screen: Option<u32>,
    pub bt: bool,
    pub addons: bool,
}

impl Needs {
    /// What a device page reads.
    pub fn page(d: Dev) -> Needs {
        let n = Needs { detail: true, st: true, ..Needs::default() };
        match d {
            Dev::Cpu => Needs { cpu: true, ..n },
            Dev::Gpu => Needs { gpu: true, ..n },
            Dev::Net => Needs { net: true, ping: true, app_net: true, ..n },
            Dev::Battery => Needs { bat: true, ..n },
            Dev::Disk(_) => Needs { app_disk: true, ..n },
            Dev::Display(i) => Needs { screen: Some(i), ..n },
            Dev::Bluetooth => Needs { bt: true, ..n },
            Dev::Addons => Needs { addons: true, ..n },
            Dev::Mem => n,
        }
    }

    /// Both. The open page's screen is the one measured (`self` is the page).
    pub fn or(self, o: Needs) -> Needs {
        Needs {
            detail: self.detail || o.detail,
            cpu: self.cpu || o.cpu,
            gpu: self.gpu || o.gpu,
            net: self.net || o.net,
            ping: self.ping || o.ping,
            bat: self.bat || o.bat,
            app_net: self.app_net || o.app_net,
            app_disk: self.app_disk || o.app_disk,
            st: self.st || o.st,
            screen: self.screen.or(o.screen),
            bt: self.bt || o.bt,
            addons: self.addons || o.addons,
        }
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
    /// Measured refresh of `measured`, Hz (0 = not measured yet).
    pub measured_hz: f32,
    /// The screen being measured.
    pub measured: Option<u32>,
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
    // ---- Add-ons (read while the Monitor page is on screen and an add-on is on)
    pub addons: Arc<addons::Addons>,
}
